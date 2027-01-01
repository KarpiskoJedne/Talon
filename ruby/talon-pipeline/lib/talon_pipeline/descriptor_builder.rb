# frozen_string_literal: true

require 'json'

module TalonPipeline
  # Generates module descriptors for every registry block, entity, and mechanic,
  # then merges optional explicit overrides from the registry source.
  module DescriptorBuilder
    GRAVITY_SCHEMA = {
      'type' => 'object',
      'properties' => {
        'multiplier' => {
          'type' => 'number',
          'default' => 0.08
        }
      }
    }.freeze

    module_function

    def build(registry, module_overrides: {})
      descriptors = {}

      registry.blocks.each do |name, _id|
        id = "block:#{TalonPipeline.unqualified_name(name)}"
        descriptors[id] = default_descriptor(
          id: id,
          kind: 'block',
          display_name: name,
          registry: registry,
          native_component: 'block:generic'
        )
      end

      registry.entities.each do |name, _props|
        id = "mob:#{TalonPipeline.unqualified_name(name)}"
        descriptors[id] = default_descriptor(
          id: id,
          kind: 'mob',
          display_name: name,
          registry: registry,
          native_component: 'mob:generic'
        )
      end

      registry.mechanics.each_key do |key|
        id = "mechanic:#{TalonPipeline.unqualified_name(key)}"
        descriptors[id] = default_descriptor(
          id: id,
          kind: 'mechanic',
          display_name: key,
          registry: registry,
          native_component: nil
        )
      end

      registry.modules.each do |id, attrs|
        descriptors[id] = merge_explicit(descriptors[id], id, attrs, registry)
      end

      apply_module_overrides!(descriptors, module_overrides)
      descriptors.values.sort_by { |descriptor| descriptor['id'] }
    end

    def apply_module_overrides!(descriptors, module_overrides)
      module_overrides.each do |id, enabled|
        descriptor = descriptors[id]
        raise RegistryError, "module override references unknown module #{id}" unless descriptor

        unless [true, false].include?(enabled)
          raise RegistryError, "module #{id} override must be true or false"
        end

        descriptor['default_enabled'] = enabled
      end
    end

    def default_descriptor(id:, kind:, display_name:, registry:, native_component:)
      TalonPipeline.validate_module_id!(id)
      {
        'id' => id,
        'kind' => kind,
        'display_name' => display_name.to_s,
        'min_protocol' => registry.min_protocol,
        'max_protocol' => registry.max_protocol,
        'default_enabled' => true,
        'live_toggle' => kind == 'mechanic' && id == 'mechanic:gravity',
        'behavior' => 'generated',
        'dependencies' => [],
        'conflicts' => [],
        'native_component' => native_component,
        'config_schema' => nil
      }
    end

    def merge_explicit(base, id, attrs, registry)
      TalonPipeline.validate_module_id!(id)
      prefix_kind = id.split(':', 2).first
      attrs = TalonPipeline.snake_keys(attrs)

      kind = if attrs.key?('kind')
               TalonPipeline.normalize_kind!(attrs['kind'])
             elsif base
               base['kind']
             else
               prefix_kind
             end
      unless kind == prefix_kind
        raise RegistryError, "module #{id} kind #{kind} does not match its prefix #{prefix_kind}"
      end

      descriptor = if base
                     base.dup
                   else
                     default_descriptor(
                       id: id,
                       kind: kind,
                       display_name: attrs.fetch('display_name', id),
                       registry: registry,
                       native_component: nil
                     )
                   end

      descriptor['kind'] = kind
      descriptor['display_name'] = attrs['display_name'].to_s if attrs.key?('display_name')
      apply_protocol_range!(descriptor, attrs, registry)
      if attrs.key?('default_enabled')
        descriptor['default_enabled'] = boolean!(attrs['default_enabled'], "module #{id} default_enabled")
      end
      if attrs.key?('live_toggle')
        descriptor['live_toggle'] = boolean!(attrs['live_toggle'], "module #{id} live_toggle")
      end
      if attrs.key?('behavior')
        descriptor['behavior'] = TalonPipeline.normalize_behavior!(attrs['behavior'])
      end
      if attrs.key?('dependencies')
        descriptor['dependencies'] = module_ids!(attrs['dependencies'], "module #{id} dependencies")
      end
      if attrs.key?('conflicts')
        descriptor['conflicts'] = module_ids!(attrs['conflicts'], "module #{id} conflicts")
      end
      if attrs.key?('native_component')
        value = attrs['native_component']
        descriptor['native_component'] = value.nil? ? nil : value.to_s
      end
      if attrs.key?('config_schema')
        descriptor['config_schema'] = normalize_config_schema(attrs['config_schema'], id)
      end
      descriptor
    end

    def apply_protocol_range!(descriptor, attrs, registry)
      min = registry.min_protocol
      max = registry.max_protocol
      if attrs.key?('protocol_range')
        raw = attrs['protocol_range']
        case raw
        when Hash
          hash = TalonPipeline.snake_keys(raw)
          min = hash.fetch('min', hash['min_protocol'])
          max = hash.fetch('max', hash['max_protocol'])
        when Array
          raise RegistryError, "module #{descriptor['id']} protocol_range must have two elements" unless raw.length == 2

          min, max = raw
        else
          raise RegistryError, "module #{descriptor['id']} protocol_range must be an object or array"
        end
      end
      min = attrs['min_protocol'] if attrs.key?('min_protocol')
      max = attrs['max_protocol'] if attrs.key?('max_protocol')
      min = descriptor['min_protocol'] if min.nil?
      max = descriptor['max_protocol'] if max.nil?
      unless min.is_a?(Integer) && max.is_a?(Integer) &&
             min >= 0 && max <= 0xFFFF_FFFF && min <= max
        raise RegistryError, "module #{descriptor['id']} has invalid protocol range #{min}..#{max}"
      end

      descriptor['min_protocol'] = min
      descriptor['max_protocol'] = max
    end

    def module_ids!(raw, label)
      raise RegistryError, "#{label} must be an array" unless raw.is_a?(Array)

      raw.map do |value|
        id = value.to_s
        TalonPipeline.validate_module_id!(id)
        id
      end.uniq.sort
    end

    def normalize_config_schema(raw, id)
      case raw
      when nil
        nil
      when Hash
        raw
      when String
        return nil if raw.empty?

        parsed = JSON.parse(raw)
        raise RegistryError, "module #{id} config_schema must be a JSON object" unless parsed.is_a?(Hash)

        parsed
      else
        raise RegistryError, "module #{id} config_schema must be an object, JSON string, or null"
      end
    rescue JSON::ParserError => e
      raise RegistryError, "module #{id} config_schema is not valid JSON: #{e.message}"
    end

    def boolean!(value, label)
      return value if value == true || value == false

      raise RegistryError, "#{label} must be true or false"
    end
  end
end
