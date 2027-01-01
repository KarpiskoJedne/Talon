# frozen_string_literal: true

require 'json'
require 'digest'

module TalonPipeline
  # Loads a vanilla file manifest exported by
  # node/talon-proto-lab/scripts/export-vanilla-files.js and validates
  # that every recorded file exists on disk with the recorded size
  # and sha256. Each file is exposed as a module record with id
  # "vanilla:<path>".
  class VanillaFiles
    attr_reader :version, :protocol, :files, :manifest_path

    def self.load(manifest_path, module_overrides: {})
      new(manifest_path, module_overrides: module_overrides)
    end

    def initialize(manifest_path, module_overrides: {})
      @manifest_path = File.expand_path(manifest_path)
      unless File.file?(@manifest_path)
        raise ManifestError, "vanilla files manifest not found: #{@manifest_path}"
      end
      parsed = JSON.parse(File.binread(@manifest_path))
      unless parsed.is_a?(Hash)
        raise ManifestError, 'vanilla files manifest must be a JSON object'
      end
      @version = required_string(parsed, 'version', 'vanilla files manifest')
      @protocol = required_integer(parsed, 'protocol', 'vanilla files manifest')
      raw_files = parsed.fetch('files') { raise ManifestError, 'vanilla files manifest missing files' }
      unless raw_files.is_a?(Array)
        raise ManifestError, 'vanilla files manifest files must be an Array'
      end
      @files = raw_files.map { |file| parse_file(file) }
      validate_files!
      apply_module_overrides!(module_overrides)
    end

    # Module ids for every enabled vanilla file (one module per file).
    def module_ids
      files.map { |file| "vanilla:#{file['path']}" }
    end

    private

    def required_string(hash, key, label)
      value = hash.fetch(key) { raise ManifestError, "#{label} missing #{key}" }
      raise ManifestError, "#{label} #{key} must be a string" unless value.is_a?(String) && !value.empty?
      value
    end

    def required_integer(hash, key, label)
      value = hash.fetch(key) { raise ManifestError, "#{label} missing #{key}" }
      raise ManifestError, "#{label} #{key} must be an integer" unless value.is_a?(Integer)
      value
    end

    def parse_file(file)
      unless file.is_a?(Hash)
        raise ManifestError, 'vanilla file entry must be an object'
      end
      path = required_string(file, 'path', 'vanilla file entry')
      size = file.fetch('size') { raise ManifestError, "vanilla file #{path} missing size" }
      unless size.is_a?(Integer) && size >= 0
        raise ManifestError, "vanilla file #{path} size must be a non-negative integer"
      end
      sha256 = required_string(file, 'sha256', "vanilla file #{path}")
      unless sha256.match?(/\A[0-9a-f]{64}\z/)
        raise ManifestError, "vanilla file #{path} sha256 must be a 64 character hex string"
      end
      { 'path' => path, 'size' => size, 'sha256' => sha256 }
    end

    def validate_files!
      base = File.dirname(@manifest_path)
      files.each do |file|
        absolute = File.join(base, file['path'])
        unless File.file?(absolute)
          raise ManifestError, "vanilla file missing on disk: #{file['path']}"
        end
        content = File.binread(absolute)
        unless content.bytesize == file['size']
          raise ManifestError, "size mismatch for #{file['path']}"
        end
        digest = Digest::SHA256.hexdigest(content)
        unless digest == file['sha256']
          raise ManifestError, "sha256 mismatch for #{file['path']}"
        end
      end
    end

    def apply_module_overrides!(module_overrides)
      unless module_overrides.is_a?(Hash)
        raise ManifestError, 'module_overrides must be a Hash'
      end
      overrides = {}
      module_overrides.each do |id, enabled|
        unless [true, false].include?(enabled)
          raise ManifestError, "module #{id} override must be true or false"
        end
        overrides[id] = enabled
      end
      known_ids = files.map { |file| "vanilla:#{file['path']}" }
      unknown_ids = overrides.keys - known_ids
      unless unknown_ids.empty?
        raise ManifestError, "module override references unknown module #{unknown_ids.first}"
      end
      @files = files.select do |file|
        id = "vanilla:#{file['path']}"
        !overrides.key?(id) || overrides[id]
      end
    end
  end
end
