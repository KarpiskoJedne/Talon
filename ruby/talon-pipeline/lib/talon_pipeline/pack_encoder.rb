# frozen_string_literal: true

require 'json'

module TalonPipeline
  # Encodes format v2 (TAL2) and v3 (TAL3) packs exactly as specified in
  # spec/data-format/talon-v2.md and spec/data-format/talon-v3.md.
  class PackEncoder
    MAGIC = 'TAL2'
    MAGIC_V2 = 'TAL2'
    MAGIC_V3 = 'TAL3'

    class << self
      def encode(pack)
        new.encode(pack)
      end

      def encode_string(value)
        bytes = value.to_s.encode(Encoding::UTF_8).b
        if bytes.bytesize > 0xFFFF
          raise FormatError, "string is too long for u16 length prefix (#{bytes.bytesize} bytes)"
        end

        [bytes.bytesize].pack('n') + bytes
      end
    end

    def encode(pack)
      pack = stringify_hash(pack)
      registries = normalize_registries(fetched(pack, 'registries', nil))
      output = String.new(encoding: Encoding::BINARY)
      output << (registries.nil? ? MAGIC_V2 : MAGIC_V3)
      output << [registries.nil? ? 2 : 3].pack('n')
      output << [u32!(fetched(pack, 'protocol'), 'protocol', min: 1)].pack('N')
      output << self.class.encode_string(fetched(pack, 'release_version', '').to_s)
      output << [u32!(fetched(pack, 'data_version', 0), 'data_version')].pack('N')

      blocks = normalize_blocks(fetched(pack, 'blocks', {}))
      output << [blocks.length].pack('N')
      blocks.each do |name, id|
        output << self.class.encode_string(name)
        output << [id].pack('N')
      end

      entities = normalize_entities(fetched(pack, 'entities', {}))
      output << [entities.length].pack('N')
      entities.each do |name, props|
        output << self.class.encode_string(name)
        output << [props[:id]].pack('l>')
        output << [props[:health]].pack('g')
        output << [props[:attack_damage]].pack('g')
        output << [props[:movement_speed]].pack('g')
      end

      mechanics = normalize_mechanics(fetched(pack, 'mechanics', {}))
      output << [mechanics.length].pack('N')
      mechanics.each do |key, value|
        output << self.class.encode_string(key)
        output << self.class.encode_string(value)
      end

      modules = normalize_modules(fetched(pack, 'modules', []))
      output << [modules.length].pack('N')
      modules.each { |mod| encode_module(output, mod) }

      encode_registries(output, registries) unless registries.nil?
      output
    end

    private

    def fetched(hash, key, default = :__missing__)
      if hash.key?(key)
        hash[key]
      elsif default == :__missing__
        raise FormatError, "missing required pack field #{key.inspect}"
      else
        default
      end
    end

    def stringify_hash(hash)
      raise FormatError, 'pack must be a Hash' unless hash.is_a?(Hash)

      hash.each_with_object({}) { |(key, value), result| result[key.to_s] = value }
    end

    def normalize_blocks(blocks)
      raise FormatError, 'blocks must be a Hash' unless blocks.is_a?(Hash)

      seen = {}
      blocks.each_with_object({}) do |(name, id), result|
        name = name.to_s
        raise FormatError, "duplicate block entry #{name}" if seen[name]

        seen[name] = true
        result[name] = u32!(id, "block #{name} id")
      end.sort.to_h
    end

    def normalize_entities(entities)
      raise FormatError, 'entities must be a Hash' unless entities.is_a?(Hash)

      seen = {}
      normalized = entities.each_with_object({}) do |(name, raw_props), result|
        name = name.to_s
        raise FormatError, "duplicate entity entry #{name}" if seen[name]

        seen[name] = true
        props = stringify_hash(raw_props)
        id = i32!(fetched(props, 'id', 0), "entity #{name} id")
        health = f32!(fetched(props, 'health', 20.0), "entity #{name} health")
        attack = f32!(fetched(props, 'attack_damage', 1.0), "entity #{name} attack_damage")
        speed = f32!(fetched(props, 'movement_speed', 0.2), "entity #{name} movement_speed")
        result[name] = {
          id: id,
          health: health,
          attack_damage: attack,
          movement_speed: speed
        }
      end
      normalized.sort.to_h
    end

    def normalize_mechanics(mechanics)
      raise FormatError, 'mechanics must be a Hash' unless mechanics.is_a?(Hash)

      seen = {}
      mechanics.each_with_object({}) do |(key, value), result|
        key = key.to_s
        raise FormatError, "duplicate mechanic entry #{key}" if seen[key]

        seen[key] = true
        unless value.is_a?(String) || value.is_a?(Numeric) || value == true || value == false
          raise FormatError, "mechanic #{key} value must be a scalar"
        end
        result[key] = value.to_s
      end.sort.to_h
    end

    def normalize_registries(raw)
      return nil if raw.nil?
      raise FormatError, 'registries must be an Array' unless raw.is_a?(Array)

      seen = {}
      raw.map do |raw_registry|
        unless raw_registry.is_a?(Hash)
          raise FormatError, 'registry definition must be a Hash'
        end

        registry = stringify_hash(raw_registry)
        name = registry['name'].to_s
        raise FormatError, 'registry name cannot be empty' if name.empty?
        raise FormatError, "duplicate registry entry #{name}" if seen[name]

        seen[name] = true
        raw_entries = fetched(registry, 'entries')
        raise FormatError, "registry #{name} entries must be an Array" unless raw_entries.is_a?(Array)

        entry_names = {}
        entries = raw_entries.map do |raw_entry|
          unless raw_entry.is_a?(Hash)
            raise FormatError, "registry #{name} entry must be a Hash"
          end

          entry = stringify_hash(raw_entry)
          entry_name = entry['name'].to_s
          raise FormatError, "registry #{name} entry name cannot be empty" if entry_name.empty?
          if entry_names[entry_name]
            raise FormatError, "registry #{name} has duplicate entry #{entry_name}"
          end

          entry_names[entry_name] = true
          { name: entry_name, nbt: normalize_registry_nbt(entry, "registry #{name} entry #{entry_name}") }
        end
        { name: name, entries: entries }
      end
    end

    def normalize_registry_nbt(entry, label)
      bytes = if entry.key?('nbt')
                raw = entry['nbt']
                raise FormatError, "#{label} nbt must be a String" unless raw.is_a?(String)

                raw.b
              elsif entry.key?('nbt_base64')
                raw = entry['nbt_base64']
                raise FormatError, "#{label} nbt_base64 must be a String" unless raw.is_a?(String)

                begin
                  raw.unpack1('m0')
                rescue ArgumentError => e
                  raise FormatError, "#{label} has invalid base64 NBT: #{e.message}"
                end
              else
                raise FormatError, "#{label} is missing NBT data (nbt or nbt_base64)"
              end
      raise FormatError, "#{label} NBT is empty" if bytes.empty?
      unless bytes.getbyte(0) == 0x0a
        raise FormatError, "#{label} NBT must start with a compound tag (0x0a)"
      end
      if bytes.bytesize > MAX_REGISTRY_NBT_BYTES
        raise FormatError, "#{label} NBT is too large (#{bytes.bytesize} bytes)"
      end

      bytes
    end

    def encode_registries(output, registries)
      output << [registries.length].pack('N')
      registries.each do |registry|
        output << self.class.encode_string(registry[:name])
        output << [registry[:entries].length].pack('N')
        registry[:entries].each do |entry|
          output << self.class.encode_string(entry[:name])
          output << [entry[:nbt].bytesize].pack('N')
          output << entry[:nbt]
        end
      end
    end

    def normalize_modules(modules)
      raise FormatError, 'modules must be an Array' unless modules.is_a?(Array)

      seen = {}
      normalized = modules.map do |raw_module|
        mod = stringify_hash(raw_module)
        id = mod['id'].to_s
        TalonPipeline.validate_module_id!(id)
        raise FormatError, "duplicate module descriptor #{id}" if seen[id]

        seen[id] = true
        kind = TalonPipeline.normalize_kind!(fetched(mod, 'kind', id.split(':', 2).first))
        unless id.split(':', 2).first == kind
          raise FormatError, "module #{id} has kind #{kind} but ID prefix says #{id.split(':', 2).first}"
        end

        min_protocol = u32!(fetched(mod, 'min_protocol', DEFAULT_MIN_PROTOCOL), "module #{id} min_protocol")
        max_protocol = u32!(fetched(mod, 'max_protocol', DEFAULT_MAX_PROTOCOL), "module #{id} max_protocol")
        if min_protocol > max_protocol
          raise FormatError, "module #{id} has inverted protocol range #{min_protocol}..=#{max_protocol}"
        end

        {
          id: id,
          kind: kind,
          display_name: fetched(mod, 'display_name', id).to_s,
          min_protocol: min_protocol,
          max_protocol: max_protocol,
          default_enabled: bool!(fetched(mod, 'default_enabled', true), "module #{id} default_enabled"),
          live_toggle: bool!(fetched(mod, 'live_toggle', false), "module #{id} live_toggle"),
          behavior: TalonPipeline.normalize_behavior!(fetched(mod, 'behavior', 'generated')),
          dependencies: module_id_list(mod, 'dependencies', id),
          conflicts: module_id_list(mod, 'conflicts', id),
          native_component: normalize_native_component(fetched(mod, 'native_component', nil), id),
          config_schema: normalize_config_schema(fetched(mod, 'config_schema', nil), id)
        }
      end
      normalized.sort_by { |mod| mod[:id] }
    end

    def module_id_list(mod, field, id)
      raw = fetched(mod, field, [])
      raise FormatError, "module #{id} #{field} must be an Array" unless raw.is_a?(Array)

      values = raw.map { |value| TalonPipeline.validate_module_id!(value.to_s) }.sort
      if values.length > 0xFFFF
        raise FormatError, "module #{id} has too many #{field} (#{values.length})"
      end

      values
    end

    def normalize_native_component(value, id)
      return nil if value.nil?

      component = value.to_s
      if component.encode(Encoding::UTF_8).bytesize > 0xFFFF
        raise FormatError, "module #{id} native_component is too long"
      end

      component
    end

    def normalize_config_schema(value, id)
      case value
      when nil
        ''
      when Hash
        TalonPipeline.canonical_json(value)
      when String
        return '' if value.empty?

        parsed = JSON.parse(value)
        raise FormatError, "module #{id} config_schema must be a JSON object" unless parsed.is_a?(Hash)

        TalonPipeline.canonical_json(parsed)
      else
        raise FormatError, "module #{id} config_schema must be a Hash, JSON string, or nil"
      end
    rescue JSON::ParserError => e
      raise FormatError, "module #{id} config_schema is not valid JSON: #{e.message}"
    end

    def encode_module(output, mod)
      output << self.class.encode_string(mod[:id])
      output << [MODULE_KIND_BYTES.fetch(mod[:kind])].pack('C')
      output << self.class.encode_string(mod[:display_name])
      output << [mod[:min_protocol]].pack('N')
      output << [mod[:max_protocol]].pack('N')
      output << [mod[:default_enabled] ? 1 : 0].pack('C')
      output << [mod[:live_toggle] ? 1 : 0].pack('C')
      output << [BEHAVIOR_BYTES.fetch(mod[:behavior])].pack('C')

      output << [mod[:dependencies].length].pack('n')
      mod[:dependencies].each { |dependency| output << self.class.encode_string(dependency) }

      output << [mod[:conflicts].length].pack('n')
      mod[:conflicts].each { |conflict| output << self.class.encode_string(conflict) }

      if mod[:native_component].nil?
        output << [0].pack('C')
      else
        output << [1].pack('C')
        output << self.class.encode_string(mod[:native_component])
      end

      output << self.class.encode_string(mod[:config_schema])
    end

    def u32!(value, label, min: 0)
      raise FormatError, "#{label} must be an Integer" unless value.is_a?(Integer)

      unless value >= min && value <= 0xFFFF_FFFF
        raise FormatError, "#{label} out of u32 range: #{value}"
      end

      value
    end

    def i32!(value, label)
      raise FormatError, "#{label} must be an Integer" unless value.is_a?(Integer)
      unless value >= -0x8000_0000 && value <= 0x7FFF_FFFF
        raise FormatError, "#{label} out of i32 range: #{value}"
      end

      value
    end

    def f32!(value, label)
      raise FormatError, "#{label} must be numeric" unless value.is_a?(Numeric)

      float = value.to_f
      raise FormatError, "#{label} must be finite" unless float.finite?

      float
    end

    def bool!(value, label)
      return value if value == true || value == false

      raise FormatError, "#{label} must be true or false"
    end
  end
end
