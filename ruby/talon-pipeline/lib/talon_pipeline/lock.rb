# frozen_string_literal: true

require 'json'
require 'digest'

module TalonPipeline
  module Lock
    SCHEMA_VERSION = 1
    VOLATILE_SOURCE_KEYS = %w[fetched_at].freeze

    module_function

    def load(path)
      raise LockError, "lock file not found: #{path}" unless File.file?(path)

      parsed = JSON.parse(File.binread(path))
      raise LockError, "lock file #{path} must be a JSON object" unless parsed.is_a?(Hash)

      parsed
    rescue JSON::ParserError => e
      raise LockError, "could not parse lock file #{path}: #{e.message}"
    end

    def load_if_exists(path)
      return nil unless File.file?(path)

      load(path)
    end

    # Fingerprints semantic lock content while ignoring timestamps that change
    # on every sync even when the release set is unchanged.
    def fingerprint(lock)
      semantic = deep_dup(lock)
      semantic.delete('fingerprint')
      semantic.delete('generated_at')
      sources = semantic['sources']
      if sources.is_a?(Hash)
        manifest = sources['manifest']
        if manifest.is_a?(Hash)
          VOLATILE_SOURCE_KEYS.each { |key| manifest.delete(key) }
        end
      end
      Digest::SHA256.hexdigest(TalonPipeline.canonical_json(semantic))
    end

    def deep_dup(value)
      case value
      when Hash
        value.each_with_object({}) { |(key, item), copy| copy[key] = deep_dup(item) }
      when Array
        value.map { |item| deep_dup(item) }
      else
        value
      end
    end
  end
end
