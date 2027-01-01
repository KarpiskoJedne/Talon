# frozen_string_literal: true

require 'fileutils'
require 'json'
require 'time'

module TalonPipeline
  BuildResult = Struct.new(
    :output_dir,
    :report_path,
    :report,
    :packs,
    :checksums,
    keyword_init: true
  )

  # Builds one v2 pack per unique protocol in the lock from offline registry
  # data, writing packs plus a checksum/coverage report atomically.
  class Builder
    attr_reader :registry, :output_dir, :cache_dir, :lock_path

    class << self
      def pack_hash(registry_source:, protocol:, release_version:, data_version:, descriptors: nil)
        protocol = Integer(protocol)
        descriptors ||= DescriptorBuilder.build(
          registry_source,
          module_overrides: registry_source.respond_to?(:module_overrides) ? registry_source.module_overrides : {}
        )
        # A pack for a given protocol only carries the modules (and the
        # registry data entries they describe) that the version's
        # protocol supports.
        included = enabled_descriptors(descriptors, protocol)
        included_ids = included.map { |mod| mod['id'] }
        known_ids = Array(descriptors).map { |mod| mod['id'] }
        pack = {
          'protocol' => protocol,
          'release_version' => release_version.to_s,
          'data_version' => Integer(data_version || 0),
          'blocks' => supported_data_entries(registry_source.blocks, 'block', included_ids, known_ids),
          'entities' => supported_data_entries(registry_source.entities, 'mob', included_ids, known_ids),
          'mechanics' => supported_data_entries(registry_source.mechanics, 'mechanic', included_ids, known_ids),
          'modules' => included
        }
        pack['registries'] = registry_source.registries unless registry_source.registries.empty?
        pack
      end

      # Only default-enabled modules are included in a pack; a module
      # explicitly disabled via module_overrides (or a registry with
      # default_enabled: false) is opt-out and is excluded.
      # When a protocol is given, a module is also kept only when its
      # protocol range contains the protocol.
      def enabled_descriptors(descriptors, protocol = nil)
        Array(descriptors).select do |mod|
          next false if mod['default_enabled'] == false
          next false if protocol && !supports_protocol?(mod, protocol)
          true
        end
      end

      def supports_protocol?(mod, protocol)
        min = mod['min_protocol'] || TalonPipeline::DEFAULT_MIN_PROTOCOL
        max = mod['max_protocol'] || TalonPipeline::DEFAULT_MAX_PROTOCOL
        protocol >= min && protocol <= max
      end

      # Keep only the registry data entries whose module id is in the
      # included set, so data and module descriptors stay in sync.
      # Entries without any descriptor are kept so coverage checks can
      # report the missing module.
      def supported_data_entries(data, prefix, included_ids, known_ids)
        data.select do |name, _value|
          id = "#{prefix}:#{TalonPipeline.unqualified_name(name)}"
          included_ids.include?(id) || !known_ids.include?(id)
        end
      end
    end

    def initialize(registry_source:, output_dir: DEFAULT_PACKS_DIR, lock_path: nil, lock: nil,
                   cache_dir: DEFAULT_CACHE_DIR, descriptor_builder: DescriptorBuilder,
                   clock: -> { Time.now.utc })
      @registry = registry_source
      @output_dir = File.expand_path(output_dir)
      @lock_path = lock_path && File.expand_path(lock_path)
      @lock = lock
      @cache_dir = File.expand_path(cache_dir)
      @descriptor_builder = descriptor_builder
      @clock = clock
    end

    def build_all(protocols: nil, write_report: true)
      lock = load_lock
      protocol_map = protocol_release_map(lock)
      selected = if protocols.nil?
                   protocol_map.keys.sort
                 else
                   Array(protocols).map { |value| Integer(value) }.uniq.sort
                 end
      selected.each do |protocol|
        unless protocol_map.key?(protocol)
          raise UnknownProtocolError,
                "Protocol #{protocol} is not present in lock #{@lock_path || '(in-memory)'}; " \
                "known protocols: #{protocol_map.keys.sort.join(', ')}"
        end
      end

      entries = []
      checksums = {}
      pending_writes = []
      selected.each do |protocol|
        release = protocol_map.fetch(protocol)
        data_version = resolve_data_version(release)
        pack = build_pack_hash(protocol: protocol, release_version: release, data_version: data_version)
        coverage = Coverage.validate!(pack, label: "protocol #{protocol} pack")
        bytes = PackEncoder.encode(pack)
        filename = "v#{protocol}.talon"
        pending_writes << [File.join(@output_dir, filename), bytes]
        sha256 = TalonPipeline.sha256_bytes(bytes)
        checksums[filename] = sha256
        entries << {
          'protocol' => protocol,
          'release' => release,
          'data_version' => data_version,
          'file' => filename,
          'sha256' => sha256,
          'size' => bytes.bytesize,
          'blocks' => pack['blocks'].length,
          'entities' => pack['entities'].length,
          'mechanics' => pack['mechanics'].length,
          'modules' => pack['modules'].length,
          'coverage' => coverage
        }
      end

      pending_writes.each { |path, bytes| TalonPipeline.atomic_write(path, bytes) }

      report = {
        'schema_version' => 1,
        'generated_at' => @clock.call.utc.iso8601,
        'lock_fingerprint' => lock['fingerprint'],
        'registry' => @registry.to_report,
        'checksums' => checksums,
        'packs' => entries
      }
      report_path = File.join(@output_dir, 'report.json')
      TalonPipeline.atomic_write(report_path, "#{JSON.pretty_generate(report)}\n") if write_report
      BuildResult.new(
        output_dir: @output_dir,
        report_path: write_report ? report_path : nil,
        report: report,
        packs: entries,
        checksums: checksums
      )
    end

    def build_single(protocol:, release:, data_version: nil, write_report: true)
      protocol = Integer(protocol)
      release = release.to_s
      raise UsageError, 'release version cannot be empty' if release.empty?

      data_version = resolve_data_version(release) if data_version.nil?
      pack = build_pack_hash(protocol: protocol, release_version: release, data_version: data_version)
      coverage = Coverage.validate!(pack, label: "protocol #{protocol} pack")
      bytes = PackEncoder.encode(pack)
      filename = "v#{protocol}.talon"
      path = File.join(@output_dir, filename)
      TalonPipeline.atomic_write(path, bytes)
      sha256 = TalonPipeline.sha256_bytes(bytes)
      entry = {
        'protocol' => protocol,
        'release' => release,
        'data_version' => Integer(data_version),
        'file' => filename,
        'sha256' => sha256,
        'size' => bytes.bytesize,
        'blocks' => pack['blocks'].length,
        'entities' => pack['entities'].length,
        'mechanics' => pack['mechanics'].length,
        'modules' => pack['modules'].length,
        'coverage' => coverage
      }
      report = {
        'schema_version' => 1,
        'generated_at' => @clock.call.utc.iso8601,
        'lock_fingerprint' => nil,
        'registry' => @registry.to_report,
        'checksums' => { filename => sha256 },
        'packs' => [entry]
      }
      report_path = File.join(@output_dir, 'report.json')
      TalonPipeline.atomic_write(report_path, "#{JSON.pretty_generate(report)}\n") if write_report
      BuildResult.new(
        output_dir: @output_dir,
        report_path: write_report ? report_path : nil,
        report: report,
        packs: [entry],
        checksums: { filename => sha256 }
      )
    end

    def build_pack_hash(protocol:, release_version:, data_version:)
      overrides = @registry.respond_to?(:module_overrides) ? @registry.module_overrides : {}
      descriptors = @descriptor_builder.build(@registry, module_overrides: overrides)
      self.class.pack_hash(
        registry_source: @registry,
        protocol: protocol,
        release_version: release_version,
        data_version: data_version,
        descriptors: descriptors
      )
    end

    private

    def load_lock
      return @lock if @lock

      raise LockError, 'builder requires a lock path or lock hash' if @lock_path.nil?

      @lock = Lock.load(@lock_path)
    end

    def protocol_release_map(lock)
      groups = lock['protocols']
      map = {}
      if groups.is_a?(Array) && !groups.empty?
        groups.each do |group|
          next unless group.is_a?(Hash)

          protocol = group['protocol']
          canonical = group['canonical_release']
          unless protocol.is_a?(Integer) && canonical.is_a?(String) && !canonical.empty?
            raise LockError, "lock protocol group is malformed: #{group.inspect}"
          end
          raise LockError, "lock contains duplicate protocol group #{protocol}" if map.key?(protocol)

          map[protocol] = canonical
        end
      else
        releases = lock['releases']
        raise LockError, 'lock has no releases array' unless releases.is_a?(Array)

        canonical = releases.select { |release| release.is_a?(Hash) && release['canonical'] }
        canonical.each do |release|
          protocol = release['protocol']
          version = release['version']
          unless protocol.is_a?(Integer) && version.is_a?(String)
            raise LockError, "lock release entry is malformed: #{release.inspect}"
          end
          raise LockError, "lock contains duplicate canonical release for protocol #{protocol}" if map.key?(protocol)

          map[protocol] = version
        end
      end
      raise LockError, 'lock has no protocol canonical releases' if map.empty?

      map
    end

    def resolve_data_version(release)
      metadata_path = File.join(@cache_dir, 'metadata', "#{release}.json")
      if File.file?(metadata_path)
        begin
          metadata = JSON.parse(File.binread(metadata_path))
          if metadata.is_a?(Hash)
            value = metadata['world_version'] || metadata['data_version'] ||
                    metadata['worldVersion'] || metadata['dataVersion']
            return Integer(value) if value.is_a?(Integer) && value >= 0 && value <= 0xFFFF_FFFF
          end
        rescue JSON::ParserError, ArgumentError
          # Fall through to registry metadata or 0.
        end
      end
      return @registry.data_version if @registry.data_version

      0
    end
  end
end
