# frozen_string_literal: true

require 'json'

module TalonScript
  # Declarative sidecar action file:
  #
  #   {
  #     "client": "talon-script",
  #     "live": true,
  #     "modules": [
  #       {"id": "mechanic:gravity", "enabled": true, "config": {"multiplier": 0.08}},
  #       {"id": "mob:zombie", "enabled": false}
  #     ],
  #     "subscribe": ["player_join"]
  #   }
  class Config
    ALLOWED_KEYS = %w[client live modules subscribe].freeze
    MODULE_KEYS = %w[id enabled config].freeze
    MODULE_ID_PATTERN = /\A(?:block|mob|mechanic|item|block_entity|worldgen|command|gamerule):[A-Za-z0-9_\-.\/]+\z/.freeze

    attr_reader :client_name, :live, :modules, :subscribe

    def initialize(client_name: 'talon-script', live: false, modules: [], subscribe: [])
      @client_name = client_name
      @live = live
      @modules = modules
      @subscribe = subscribe
    end

    def self.from_file(path)
      raw = File.read(path)
      parse(raw, label: path)
    rescue SystemCallError => e
      raise ConfigError, "could not read config file #{path}: #{e.message}"
    end

    def self.parse(raw, label: 'config')
      parsed = JSON.parse(raw)
      from_hash(parsed)
    rescue JSON::ParserError => e
      raise ConfigError, "#{label} is not valid JSON: #{e.message}"
    end

    def self.from_hash(hash)
      raise ConfigError, 'config must be a JSON object' unless hash.is_a?(Hash)

      data = normalize_hash(hash)
      unknown = data.keys - ALLOWED_KEYS
      raise ConfigError, "unknown config keys: #{unknown.join(', ')}" unless unknown.empty?

      client_name = data.fetch('client', 'talon-script')
      unless client_name.is_a?(String) && !client_name.empty?
        raise ConfigError, 'config client must be a non-empty string'
      end

      live = data.fetch('live', false)
      unless live == true || live == false
        raise ConfigError, 'config live must be a boolean'
      end

      modules = parse_modules(data.fetch('modules', []))
      subscribe = parse_subscribe(data.fetch('subscribe', []))

      new(client_name: client_name, live: live, modules: modules, subscribe: subscribe)
    end

    # Returns a new config with `id=on`/`id=off` CLI overrides merged in order.
    def with_overrides(overrides)
      merged = modules.map(&:dup)
      overrides.each do |override|
        id, state = override.to_s.split('=', 2)
        if id.to_s.empty? || state.nil?
          raise ConfigError, "invalid module override #{override.inspect}; expected id=on or id=off"
        end
        enabled = case state.downcase
                  when 'on', 'true', 'enabled' then true
                  when 'off', 'false', 'disabled' then false
                  else raise ConfigError, "invalid module state #{state.inspect} in #{override.inspect}; expected on or off"
                  end
        existing = merged.find { |entry| entry['id'] == id }
        if existing
          existing['enabled'] = enabled
        else
          merged << { 'id' => id, 'enabled' => enabled }
        end
      end

      self.class.from_hash(
        'client' => client_name,
        'live' => live,
        'modules' => merged,
        'subscribe' => subscribe
      )
    end

    def with_live(force_live)
      return self unless force_live

      self.class.from_hash(
        'client' => client_name,
        'live' => true,
        'modules' => modules,
        'subscribe' => subscribe
      )
    end

    def self.parse_modules(raw)
      raise ConfigError, 'config modules must be an array' unless raw.is_a?(Array)

      raw.each_with_index.map do |entry, index|
        raise ConfigError, "config modules[#{index}] must be an object" unless entry.is_a?(Hash)

        data = normalize_hash(entry)
        unknown = data.keys - MODULE_KEYS
        raise ConfigError, "unknown keys in config modules[#{index}]: #{unknown.join(', ')}" unless unknown.empty?

        id = data['id']
        unless id.is_a?(String) && MODULE_ID_PATTERN.match?(id)
          raise ConfigError, "config modules[#{index}].id is not a valid module ID"
        end

        enabled = data['enabled']
        unless enabled == true || enabled == false
          raise ConfigError, "config modules[#{index}].enabled must be a boolean"
        end

        normalized = { 'id' => id, 'enabled' => enabled }
        if data.key?('config')
          config = data['config']
          raise ConfigError, "config modules[#{index}].config must be an object" unless config.is_a?(Hash)

          normalized['config'] = config
        end
        normalized
      end
    end
    private_class_method :parse_modules

    def self.parse_subscribe(raw)
      raise ConfigError, 'config subscribe must be an array' unless raw.is_a?(Array)

      raw.uniq.map do |event|
        unless event.is_a?(String) && !event.empty?
          raise ConfigError, 'config subscribe entries must be non-empty strings'
        end

        event
      end
    end
    private_class_method :parse_subscribe

    def self.normalize_hash(hash)
      hash.each_with_object({}) do |(key, value), result|
        unless key.is_a?(String) || key.is_a?(Symbol)
          raise ConfigError, 'config keys must be strings'
        end

        result[key.to_s] = value
      end
    end
    private_class_method :normalize_hash
  end
end
