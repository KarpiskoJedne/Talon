# frozen_string_literal: true

require 'json'

module TalonPipeline
  # Offline registry input for pack construction. A registry source contains
  # blocks, entities, mechanics, and optional explicit module descriptor
  # overrides. The built-in source is a tiny fixture, not full Minecraft data.
  class RegistrySource
    attr_reader :name, :description, :fixture, :blocks, :entities, :mechanics,
                :modules, :registries, :min_protocol, :max_protocol, :data_version,
                :path, :sha256, :module_overrides

    class << self
      def from_file(path, fixture: nil)
        absolute = File.expand_path(path)
        raw = File.binread(absolute)
        parsed = JSON.parse(raw)
        unless parsed.is_a?(Hash)
          raise RegistryError, "registry source #{absolute} must be a JSON object"
        end

        is_fixture = fixture.nil? ? parsed['fixture'] == true : fixture
        new(parsed, path: absolute, fixture: is_fixture, sha256: TalonPipeline.sha256_bytes(raw))
      rescue Errno::ENOENT
        raise RegistryError, "registry source not found: #{path}"
      rescue JSON::ParserError => e
        raise RegistryError, "could not parse registry source #{path}: #{e.message}"
      end

      def from_hash(data, fixture: false)
        new(data, path: nil, fixture: fixture, sha256: nil)
      end

      def minimal_fixture
        from_file(DEFAULT_FIXTURE_PATH, fixture: true)
      end

      def minecraft_1_20_4_fixture
        from_file(MINECRAFT_1_20_4_FIXTURE_PATH, fixture: true)
      end
    end

    def initialize(data, path: nil, fixture: false, sha256: nil)
      raise RegistryError, 'registry source must be a JSON object' unless data.is_a?(Hash)

      @path = path
      @sha256 = sha256
      @fixture = fixture
      @name = (data['name'] || (fixture ? 'minimal-fixture' : 'registry')).to_s
      @description = (data['description'] || '').to_s
      @blocks = normalize_blocks(data['blocks'] || {})
      @entities = normalize_entities(data['entities'] || {})
      @mechanics = normalize_mechanics(data['mechanics'] || {})
      @modules = normalize_modules(data['modules'] || {})
      @module_overrides = normalize_module_overrides(data['module_overrides'])
      @registries = normalize_registries(data['registries'])
      range = data['protocol_range']
      if range.nil? && (data.key?('min_protocol') || data.key?('max_protocol'))
        range = { 'min' => data['min_protocol'], 'max' => data['max_protocol'] }
      end
      @min_protocol, @max_protocol = normalize_protocol_range(range)
      @data_version = normalize_data_version(data['data_version'])

      if @fixture && @description.empty?
        @description = 'Minimal offline fixture registry data, not full Minecraft registry data.'
      end
    end

    def protocol_range
      { 'min' => @min_protocol, 'max' => @max_protocol }
    end

    def counts
      {
        'blocks' => @blocks.length,
        'entities' => @entities.length,
        'mechanics' => @mechanics.length,
        'explicit_modules' => @modules.length,
        'registries' => @registries.length,
        'registry_entries' => @registries.sum { |registry| registry['entries'].length }
      }
    end

    def to_report
      {
        'name' => @name,
        'fixture' => @fixture,
        'description' => @description,
        'path' => @path && display_path(@path),
        'sha256' => @sha256,
        'protocol_range' => protocol_range,
        'data_version' => @data_version,
        'counts' => counts
      }
    end

    private

    def normalize_blocks(raw)
      raise RegistryError, 'registry blocks must be an object' unless raw.is_a?(Hash)

      raw.each_with_object({}) do |(name, id), result|
        name = name.to_s
        raise RegistryError, 'block name cannot be empty' if name.empty?
        unless id.is_a?(Integer) && id >= 0 && id <= 0xFFFF_FFFF
          raise RegistryError, "block #{name} id must be a u32 integer"
        end

        result[name] = id
      end
    end

    def normalize_entities(raw)
      raise RegistryError, 'registry entities must be an object' unless raw.is_a?(Hash)

      raw.each_with_object({}) do |(name, props), result|
        name = name.to_s
        raise RegistryError, 'entity name cannot be empty' if name.empty?
        raise RegistryError, "entity #{name} properties must be an object" unless props.is_a?(Hash)

        props = TalonPipeline.snake_keys(props)
        id = props.fetch('id', 0)
        unless id.is_a?(Integer) && id >= -0x8000_0000 && id <= 0x7FFF_FFFF
          raise RegistryError, "entity #{name} id must be an i32 integer"
        end

        result[name] = {
          'id' => id,
          'health' => normalize_float(props.fetch('health', 20.0), "entity #{name} health"),
          'attack_damage' => normalize_float(props.fetch('attack_damage', 1.0), "entity #{name} attack_damage"),
          'movement_speed' => normalize_float(props.fetch('movement_speed', 0.2), "entity #{name} movement_speed")
        }
      end
    end

    def normalize_mechanics(raw)
      raise RegistryError, 'registry mechanics must be an object' unless raw.is_a?(Hash)

      raw.each_with_object({}) do |(key, value), result|
        key = key.to_s
        raise RegistryError, 'mechanic key cannot be empty' if key.empty?
        unless value.is_a?(String) || value.is_a?(Numeric) || value == true || value == false
          raise RegistryError, "mechanic #{key} value must be a scalar"
        end

        result[key] = value
      end
    end

    def normalize_modules(raw)
      entries = case raw
                when Hash
                  raw.map do |id, attrs|
                    raise RegistryError, "module #{id} definition must be an object" unless attrs.is_a?(Hash)

                    [id.to_s, TalonPipeline.snake_keys(attrs)]
                  end
                when Array
                  raw.map do |entry|
                    raise RegistryError, 'module definition must be an object' unless entry.is_a?(Hash)

                    data = TalonPipeline.snake_keys(entry)
                    id = data['id']
                    raise RegistryError, 'module definition is missing id' if id.nil? || id.to_s.empty?

                    [id.to_s, data.reject { |key, _| key == 'id' }]
                  end
                else
                  raise RegistryError, 'registry modules must be an object or array'
                end

      entries.each_with_object({}) do |(id, attrs), result|
        raise RegistryError, "duplicate module definition #{id}" if result.key?(id)

        result[id] = attrs
      end
    end

    def normalize_module_overrides(raw)
      return {} if raw.nil?
      raise RegistryError, 'module overrides must be an object' unless raw.is_a?(Hash)

      raw.each_with_object({}) do |(id, enabled), result|
        id = id.to_s
        TalonPipeline.validate_module_id!(id)
        unless [true, false].include?(enabled)
          raise RegistryError, "module #{id} override must be true or false"
        end
        result[id] = enabled
      end
    end

    def normalize_registries(raw)
      return [] if raw.nil?
      raise RegistryError, 'registry entries must be an array' unless raw.is_a?(Array)

      seen = {}
      raw.map do |raw_registry|
        raise RegistryError, 'registry definition must be an object' unless raw_registry.is_a?(Hash)

        registry = TalonPipeline.snake_keys(raw_registry)
        name = registry['name'].to_s
        raise RegistryError, 'registry name cannot be empty' if name.empty?
        raise RegistryError, "duplicate registry entry #{name}" if seen[name]

        seen[name] = true
        raw_entries = registry['entries']
        unless raw_entries.is_a?(Array)
          raise RegistryError, "registry #{name} entries must be an array"
        end

        entry_names = {}
        entries = raw_entries.map do |raw_entry|
          raise RegistryError, "registry #{name} entry must be an object" unless raw_entry.is_a?(Hash)

          entry = TalonPipeline.snake_keys(raw_entry)
          entry_name = entry['name'].to_s
          raise RegistryError, "registry #{name} entry name cannot be empty" if entry_name.empty?
          if entry_names[entry_name]
            raise RegistryError, "registry #{name} has duplicate entry #{entry_name}"
          end

          entry_names[entry_name] = true
          {
            'name' => entry_name,
            'nbt' => registry_entry_nbt(entry, "registry #{name} entry #{entry_name}")
          }
        end
        { 'name' => name, 'entries' => entries }
      end
    end

    def registry_entry_nbt(entry, label)
      bytes = if entry.key?('nbt_base64')
                raw = entry['nbt_base64']
                raise RegistryError, "#{label} nbt_base64 must be a String" unless raw.is_a?(String)

                begin
                  raw.unpack1('m0')
                rescue ArgumentError => e
                  raise RegistryError, "#{label} has invalid base64 NBT: #{e.message}"
                end
              elsif entry.key?('nbt')
                raw = entry['nbt']
                raise RegistryError, "#{label} nbt must be a String" unless raw.is_a?(String)

                raw.b
              else
                raise RegistryError, "#{label} is missing NBT data (nbt or nbt_base64)"
              end
      raise RegistryError, "#{label} NBT is empty" if bytes.empty?
      unless bytes.getbyte(0) == 0x0a
        raise RegistryError, "#{label} NBT must start with a compound tag (0x0a)"
      end
      if bytes.bytesize > MAX_REGISTRY_NBT_BYTES
        raise RegistryError, "#{label} NBT is too large (#{bytes.bytesize} bytes)"
      end

      bytes
    end

    def normalize_protocol_range(raw)
      return [DEFAULT_MIN_PROTOCOL, DEFAULT_MAX_PROTOCOL] if raw.nil?

      case raw
      when Hash
        hash = TalonPipeline.snake_keys(raw)
        min = hash.fetch('min', hash['min_protocol'])
        max = hash.fetch('max', hash['max_protocol'])
      when Array
        raise RegistryError, 'protocol_range array must have two elements' unless raw.length == 2

        min, max = raw
      else
        raise RegistryError, 'protocol_range must be an object or two-element array'
      end
      min ||= DEFAULT_MIN_PROTOCOL
      max ||= DEFAULT_MAX_PROTOCOL
      unless min.is_a?(Integer) && max.is_a?(Integer) &&
             min >= 0 && max <= 0xFFFF_FFFF && min <= max
        raise RegistryError, "invalid protocol range #{min}..#{max}"
      end

      [min, max]
    end

    def normalize_data_version(raw)
      return nil if raw.nil?
      unless raw.is_a?(Integer) && raw >= 0 && raw <= 0xFFFF_FFFF
        raise RegistryError, 'data_version must be a u32 integer'
      end

      raw
    end

    def normalize_float(value, label)
      raise RegistryError, "#{label} must be numeric" unless value.is_a?(Numeric)

      float = value.to_f
      raise RegistryError, "#{label} must be finite" unless float.finite?

      float
    end

    def display_path(path)
      expanded = File.expand_path(path)
      prefix = "#{REPO_ROOT}/"
      expanded.start_with?(prefix) ? expanded.delete_prefix(prefix) : path
    end
  end
end
