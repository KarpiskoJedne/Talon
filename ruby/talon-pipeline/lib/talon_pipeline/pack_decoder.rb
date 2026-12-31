# frozen_string_literal: true

require 'json'
require 'stringio'

module TalonPipeline
  # Parser for format v2 (TAL2) and v3 (TAL3) packs used by build
  # verification and `check`.
  class PackDecoder
    class << self
      def decode(bytes)
        new.decode(bytes)
      end

      def decode_file(path)
        decode(File.binread(path))
      end
    end

    def decode(bytes)
      io = StringIO.new(bytes.to_s.b)
      magic = read_exact(io, 4)
      expected_version = case magic
                         when PackEncoder::MAGIC_V2 then 2
                         when PackEncoder::MAGIC_V3 then 3
                         else raise FormatError, "invalid .talon magic bytes #{magic.inspect}"
                         end
      @format_version = expected_version

      format_version = read_u16(io)
      unless format_version == expected_version
        raise FormatError, "unsupported v#{expected_version} format version #{format_version}"
      end

      protocol = read_u32(io)
      raise FormatError, 'invalid protocol number 0' if protocol.zero?

      release_version = read_string(io)
      data_version = read_u32(io)

      blocks = {}
      read_u32(io).times do
        name = read_string(io)
        id = read_u32(io)
        raise FormatError, "duplicate block entry #{name}" if blocks.key?(name)

        blocks[name] = id
      end

      entities = {}
      read_u32(io).times do
        name = read_string(io)
        entity = {
          'id' => read_i32(io),
          'health' => read_f32(io),
          'attack_damage' => read_f32(io),
          'movement_speed' => read_f32(io)
        }
        raise FormatError, "duplicate entity entry #{name}" if entities.key?(name)

        entities[name] = entity
      end

      mechanics = {}
      read_u32(io).times do
        key = read_string(io)
        value = read_string(io)
        raise FormatError, "duplicate mechanic entry #{key}" if mechanics.key?(key)

        mechanics[key] = value
      end

      modules = []
      module_ids = {}
      read_u32(io).times do
        descriptor = read_module(io)
        id = descriptor['id']
        raise FormatError, "duplicate module descriptor #{id}" if module_ids.key?(id)

        module_ids[id] = true
        modules << descriptor
      end

      registries = expected_version == 3 ? read_registries(io) : nil

      trailing = io.read
      if trailing && !trailing.empty?
        raise FormatError, "trailing bytes after v#{expected_version} pack: #{trailing.bytesize}"
      end

      pack = {
        'protocol' => protocol,
        'release_version' => release_version,
        'data_version' => data_version,
        'blocks' => blocks,
        'entities' => entities,
        'mechanics' => mechanics,
        'modules' => modules
      }
      pack['registries'] = registries unless registries.nil?
      pack
    end

    private

    def read_registries(io)
      seen = {}
      read_u32(io).times.map do
        name = read_string(io)
        raise FormatError, 'registry name cannot be empty' if name.empty?
        raise FormatError, "duplicate registry entry #{name}" if seen[name]

        seen[name] = true
        entry_names = {}
        entries = read_u32(io).times.map do
          entry_name = read_string(io)
          raise FormatError, "registry #{name} entry name cannot be empty" if entry_name.empty?
          if entry_names[entry_name]
            raise FormatError, "registry #{name} has duplicate entry #{entry_name}"
          end

          entry_names[entry_name] = true
          length = read_u32(io)
          if length.zero?
            raise FormatError, "registry #{name} entry #{entry_name} has an empty NBT payload"
          end
          if length > MAX_REGISTRY_NBT_BYTES
            raise FormatError, "registry #{name} entry #{entry_name} NBT length #{length} exceeds limit"
          end
          nbt = read_exact(io, length)
          unless nbt.getbyte(0) == 0x0a
            raise FormatError, "registry #{name} entry #{entry_name} NBT must start with a compound tag (0x0a)"
          end

          { 'name' => entry_name, 'nbt' => nbt }
        end
        { 'name' => name, 'entries' => entries }
      end
    end

    def read_module(io)
      id = read_string(io)
      TalonPipeline.validate_module_id!(id)
      kind = TalonPipeline.normalize_kind!(read_u8(io))
      unless id.split(':', 2).first == kind
        raise FormatError, "module #{id} has kind #{kind} but ID prefix says #{id.split(':', 2).first}"
      end

      display_name = read_string(io)
      min_protocol = read_u32(io)
      max_protocol = read_u32(io)
      if min_protocol > max_protocol
        raise FormatError, "module #{id} has inverted protocol range #{min_protocol}..=#{max_protocol}"
      end

      default_enabled = read_bool(io, 'default_enabled')
      live_toggle = read_bool(io, 'live_toggle')
      behavior = TalonPipeline.normalize_behavior!(read_u8(io))

      dependencies = read_u16(io).times.map do |_|
        value = read_string(io)
        TalonPipeline.validate_module_id!(value)
        value
      end

      conflicts = read_u16(io).times.map do |_|
        value = read_string(io)
        TalonPipeline.validate_module_id!(value)
        value
      end

      native_flag = read_u8(io)
      native_component = case native_flag
                         when 0 then nil
                         when 1 then read_string(io)
                         else raise FormatError, "invalid optional flag #{native_flag}"
                         end

      schema_json = read_string(io)
      config_schema = if schema_json.empty?
                        nil
                      else
                        parsed = JSON.parse(schema_json)
                        raise FormatError, "module #{id} config_schema must be a JSON object" unless parsed.is_a?(Hash)

                        parsed
                      end

      {
        'id' => id,
        'kind' => kind,
        'display_name' => display_name,
        'min_protocol' => min_protocol,
        'max_protocol' => max_protocol,
        'default_enabled' => default_enabled,
        'live_toggle' => live_toggle,
        'behavior' => behavior,
        'dependencies' => dependencies,
        'conflicts' => conflicts,
        'native_component' => native_component,
        'config_schema' => config_schema
      }
    rescue JSON::ParserError => e
      raise FormatError, "module #{id} has invalid config schema: #{e.message}"
    end

    def read_bool(io, field)
      case read_u8(io)
      when 0 then false
      when 1 then true
      else raise FormatError, "invalid boolean for #{field}"
      end
    end

    def read_string(io)
      length = read_u16(io)
      bytes = read_exact(io, length)
      string = bytes.dup.force_encoding(Encoding::UTF_8)
      raise FormatError, 'string is not valid UTF-8' unless string.valid_encoding?

      string
    end

    def read_u8(io)
      read_exact(io, 1).unpack1('C')
    end

    def read_u16(io)
      read_exact(io, 2).unpack1('n')
    end

    def read_u32(io)
      read_exact(io, 4).unpack1('N')
    end

    def read_i32(io)
      read_exact(io, 4).unpack1('l>')
    end

    def read_f32(io)
      read_exact(io, 4).unpack1('g')
    end

    def read_exact(io, length)
      return ''.b if length.zero?

      bytes = io.read(length)
      if bytes.nil? || bytes.bytesize != length
        raise FormatError, "truncated v#{@format_version || 2} pack"
      end

      bytes
    end
  end
end
