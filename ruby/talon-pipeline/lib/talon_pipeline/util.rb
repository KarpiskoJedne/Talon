# frozen_string_literal: true

require 'digest'
require 'fileutils'
require 'json'
require 'securerandom'

module TalonPipeline
  REPO_ROOT = File.expand_path('../../../..', __dir__)
  GEM_ROOT = File.expand_path('../..', __dir__)

  DEFAULT_CACHE_DIR = File.join(REPO_ROOT, '.cache', 'talon')
  DEFAULT_HISTORICAL_PATH = File.join(REPO_ROOT, 'data', 'protocol', 'historical_releases.json')
  DEFAULT_LOCK_PATH = File.join(REPO_ROOT, 'data', 'versions.lock.json')
  DEFAULT_PACKS_DIR = File.join(REPO_ROOT, 'data', 'packs')
  DEFAULT_VANILLA_MANIFEST_PATH = File.join(REPO_ROOT, 'data', 'vanilla', '26.1.2', 'vanilla_files.json')
  DEFAULT_FIXTURE_PATH = File.join(GEM_ROOT, 'fixtures', 'minimal_registry.json')
  MINECRAFT_1_20_4_FIXTURE_PATH = File.join(GEM_ROOT, 'fixtures', 'minecraft_1_20_4_registry.json')
  MAX_REGISTRY_NBT_BYTES = 16 << 20

  MIN_VERSION = '1.9'
  DEFAULT_MIN_PROTOCOL = 107
  DEFAULT_MAX_PROTOCOL = 0xFFFF_FFFF

  MODULE_KINDS = %w[block mob mechanic item block_entity worldgen command gamerule].freeze
  MODULE_KIND_BYTES = MODULE_KINDS.each_with_index.to_h.freeze
  BEHAVIORS = %w[generated implemented partial unsupported].freeze
  BEHAVIOR_BYTES = BEHAVIORS.each_with_index.to_h.freeze
  MODULE_ID_PATTERN = /\A(block|mob|mechanic|item|block_entity|worldgen|command|gamerule):[A-Za-z0-9_\-.\/]+\z/.freeze

  module_function

  # Writes bytes atomically via a temporary file in the destination directory.
  def atomic_write(path, bytes)
    path = File.expand_path(path)
    dir = File.dirname(path)
    FileUtils.mkdir_p(dir)
    tmp = File.join(
      dir,
      ".#{File.basename(path)}.#{Process.pid}.#{Thread.current.object_id}.#{SecureRandom.hex(4)}.tmp"
    )
    begin
      File.open(tmp, 'wb') do |file|
        file.write(bytes)
        file.flush
        file.fsync
      end
      File.rename(tmp, path)
    ensure
      File.delete(tmp) if File.exist?(tmp)
    end
    path
  end

  def sha1_file(path)
    Digest::SHA1.file(path).hexdigest
  end

  def sha256_file(path)
    Digest::SHA256.file(path).hexdigest
  end

  def sha1_bytes(bytes)
    Digest::SHA1.hexdigest(bytes)
  end

  def sha256_bytes(bytes)
    Digest::SHA256.hexdigest(bytes)
  end

  def canonicalize(value)
    case value
    when Hash
      value.keys.map(&:to_s).sort.each_with_object({}) do |key, result|
        original = value.key?(key) ? value[key] : value[key.to_sym]
        result[key] = canonicalize(original)
      end
    when Array
      value.map { |item| canonicalize(item) }
    else
      value
    end
  end

  def canonical_json(value)
    JSON.generate(canonicalize(value))
  end

  def snake_keys(hash)
    hash.each_with_object({}) { |(key, value), result| result[key.to_s] = value }
  end

  def unqualified_name(name)
    name.to_s.split(':').last
  end

  def validate_module_id!(id)
    unless id.is_a?(String) && MODULE_ID_PATTERN.match?(id)
      raise FormatError, "invalid module ID #{id.inspect}; expected <kind>:<name> with a known kind"
    end
    id
  end

  def normalize_kind!(kind)
    if kind.is_a?(Integer)
      raise FormatError, "unknown module kind #{kind}" unless kind >= 0 && kind < MODULE_KINDS.length

      return MODULE_KINDS[kind]
    end
    value = kind.to_s
    raise FormatError, "unknown module kind #{kind.inspect}" unless MODULE_KINDS.include?(value)

    value
  end

  def normalize_behavior!(behavior)
    if behavior.is_a?(Integer)
      raise FormatError, "unknown module behavior #{behavior}" unless behavior >= 0 && behavior < BEHAVIORS.length

      return BEHAVIORS[behavior]
    end
    value = behavior.to_s
    raise FormatError, "unknown module behavior #{behavior.inspect}" unless BEHAVIORS.include?(value)

    value
  end

  def parse_json_object(raw, label)
    parsed = JSON.parse(raw)
    raise FormatError, "#{label} must be a JSON object" unless parsed.is_a?(Hash)

    parsed
  rescue JSON::ParserError => e
    raise FormatError, "#{label} is not valid JSON: #{e.message}"
  end
end
