# frozen_string_literal: true

require 'json'
require 'time'
require 'digest'
require 'rubygems/version'

module TalonPipeline
  SyncResult = Struct.new(
    :lock_path,
    :lock,
    :new_releases,
    :removed_releases,
    :metadata_results,
    :artifact_results,
    keyword_init: true
  ) do
    def downloaded_metadata_count
      metadata_results.count { |(_path, status)| status == :downloaded }
    end

    def cached_metadata_count
      metadata_results.count { |(_path, status)| status == :cached }
    end

    def downloaded_artifact_count
      artifact_results.count { |entry| entry[:status] == :downloaded }
    end
  end

  # Fresh-manifest version synchronization. Every call fetches the Mojang
  # version manifest from the network; latest is never derived from cache.
  class VersionSync
    DEFAULT_MANIFEST_URL = 'https://piston-meta.mojang.com/mc/game/version_manifest_v2.json'
    MIN_VERSION = '1.9'

    attr_reader :manifest_url, :lock_path, :downloader, :protocol_resolver, :workers

    def initialize(downloader:, lock_path: DEFAULT_LOCK_PATH,
                   manifest_url: DEFAULT_MANIFEST_URL,
                   historical_path: DEFAULT_HISTORICAL_PATH,
                   protocol_map_url: ProtocolResolver::PINNED_PROTOCOL_MAP_URL,
                   protocol_map_sha256: ProtocolResolver::PINNED_PROTOCOL_MAP_SHA256,
                   protocol_resolver: nil,
                   workers: 4,
                   clock: -> { Time.now.utc })
      @downloader = downloader
      @lock_path = File.expand_path(lock_path)
      @manifest_url = manifest_url
      @historical_path = historical_path
      @protocol_map_url = protocol_map_url
      @protocol_map_sha256 = protocol_map_sha256
      @workers = Integer(workers)
      @clock = clock
      @protocol_resolver = protocol_resolver || ProtocolResolver.new(
        downloader: downloader,
        historical_path: historical_path,
        protocol_map_url: protocol_map_url,
        protocol_map_sha256: protocol_map_sha256
      )
    end

    def sync(offline: false, download_artifacts: false)
      started_at = current_time.iso8601
      if offline
        manifest, = offline_manifest_source
        manifest_url = display_path(@historical_path)
        manifest_sha256 = TalonPipeline.sha256_file(@historical_path)
      else
        manifest, raw_manifest = @downloader.fetch_manifest(@manifest_url)
        manifest_url = @manifest_url
        manifest_sha256 = TalonPipeline.sha256_bytes(raw_manifest)
      end
      entries = select_release_entries(manifest)
      latest_release = manifest.dig('latest', 'release')
      if latest_release.nil? || latest_release.to_s.empty?
        raise ManifestError, 'Could not determine latest release from Mojang manifest'
      end

      latest_entry = entries.find { |entry| entry[:version] == latest_release.to_s }
      unless latest_entry
        raise ManifestError,
              "Could not find latest release #{latest_release} among stable releases >= #{MIN_VERSION}"
      end

      resolved = entries.map do |entry|
        protocol = @protocol_resolver.resolve(entry[:version])
        entry.merge(protocol: protocol)
      end

      sorted = sort_releases(resolved)
      lock = build_lock(
        sorted,
        latest_release: latest_entry[:version],
        manifest_url: manifest_url,
        manifest_sha256: manifest_sha256,
        generated_at: started_at
      )

      if offline
        download_entries = []
        metadata_results = []
        artifact_results = []
      else
        download_entries = sorted.map do |entry|
          {
            'version' => entry[:version],
            'url' => entry[:metadata_url],
            'sha1' => entry[:metadata_sha1]
          }
        end

        metadata_results = @downloader.download_metadata(download_entries, workers: @workers)
        artifact_results = if download_artifacts
                             @downloader.download_artifacts(download_entries, workers: @workers)
                           else
                             []
                           end
      end

      previous_lock = Lock.load_if_exists(@lock_path)
      previous_versions = previous_lock ? lock_versions(previous_lock) : []
      current_versions = lock['releases'].map { |release| release['version'] }
      new_releases = current_versions - previous_versions
      removed_releases = previous_versions - current_versions

      TalonPipeline.atomic_write(@lock_path, "#{JSON.pretty_generate(lock)}\n")

      SyncResult.new(
        lock_path: @lock_path,
        lock: lock,
        new_releases: new_releases,
        removed_releases: removed_releases,
        metadata_results: metadata_results,
        artifact_results: artifact_results
      )
    end

    # Selects stable release entries with version >= 1.9 using Gem::Version.
    # Snapshots and other release channels are intentionally excluded.
    def select_release_entries(manifest)
      versions = manifest['versions']
      raise ManifestError, 'Mojang version manifest has no versions array' unless versions.is_a?(Array)

      seen = {}
      versions.filter_map do |entry|
        next unless entry.is_a?(Hash)
        next unless entry['type'] == 'release'

        version = entry['id'].to_s
        next if version.empty?

        begin
          gem_version = Gem::Version.new(version)
        rescue ArgumentError
          raise ManifestError, "Mojang version manifest contains invalid release version #{version.inspect}"
        end
        next if gem_version < Gem::Version.new(MIN_VERSION)

        raise ManifestError, "Mojang version manifest contains duplicate release #{version}" if seen[version]

        seen[version] = true
        url = entry['url']
        sha1 = entry['sha1']
        if url.to_s.empty?
          raise ManifestError, "Mojang version manifest release #{version} is missing metadata URL"
        end
        if sha1.to_s.empty?
          raise ManifestError, "Mojang version manifest release #{version} is missing metadata SHA1"
        end

        {
          version: version,
          release_time: (entry['releaseTime'] || entry['release_time'] || entry['time']).to_s,
          metadata_url: url.to_s,
          metadata_sha1: sha1.to_s.downcase
        }
      end
    end

    def sort_releases(entries)
      entries.sort do |a, b|
        time_cmp = compare_release_times(b[:release_time], a[:release_time])
        next time_cmp unless time_cmp.zero?

        version_cmp = compare_versions(b[:version], a[:version])
        next version_cmp unless version_cmp.zero?

        b[:version] <=> a[:version]
      end
    end

    private

    # Builds a manifest-shaped source from the curated historical
    # releases, so offline lock generation needs no network access.
    def offline_manifest_source
      data = @protocol_resolver.historical_data
      releases = data['releases']
      raise ProtocolError, "historical protocol map #{@historical_path} has no releases array" unless releases.is_a?(Array)

      versions = releases.filter_map do |entry|
        next unless entry.is_a?(Hash)

        version = entry['version'].to_s
        url = entry['url'].to_s
        sha1 = entry['sha1'].to_s
        next if version.empty? || url.empty? || sha1.empty?

        {
          'id' => version,
          'type' => 'release',
          'url' => url,
          'sha1' => sha1,
          'releaseTime' => entry['release_time'] || entry['releaseTime'] || ''
        }
      end
      raise ProtocolError, "historical protocol map #{@historical_path} has no usable releases" if versions.empty?

      latest = versions.max_by { |entry| [entry['releaseTime'], entry['id']] }['id']
      raw = JSON.generate({ 'versions' => versions, 'latest' => { 'release' => latest } })
      [JSON.parse(raw), raw]
    end

    def current_time
      @clock.call.utc
    end

    def build_lock(sorted_entries, latest_release:, manifest_url:, manifest_sha256:, generated_at:)
      grouped = sorted_entries.group_by { |entry| entry[:protocol] }
      canonical_by_protocol = {}
      grouped.each do |protocol, entries|
        canonical_by_protocol[protocol] = entries.first[:version]
      end

      releases = sorted_entries.map do |entry|
        protocol = entry[:protocol]
        canonical = canonical_by_protocol.fetch(protocol)
        aliases = grouped.fetch(protocol).map { |item| item[:version] } - [entry[:version]]
        {
          'version' => entry[:version],
          'protocol' => protocol,
          'release_time' => entry[:release_time],
          'metadata_url' => entry[:metadata_url],
          'metadata_sha1' => entry[:metadata_sha1],
          'canonical' => entry[:version] == canonical,
          'aliases' => aliases
        }
      end

      protocol_groups = grouped.keys.sort.map do |protocol|
        versions = grouped.fetch(protocol).map { |entry| entry[:version] }
        canonical = canonical_by_protocol.fetch(protocol)
        {
          'protocol' => protocol,
          'canonical_release' => canonical,
          'releases' => versions,
          'aliases' => versions - [canonical]
        }
      end

      unique_protocols = grouped.keys.sort
      latest_protocol = sorted_entries.find { |entry| entry[:version] == latest_release }&.fetch(:protocol)
      if latest_protocol.nil?
        raise ManifestError, "Could not resolve latest release #{latest_release}"
      end

      historical_data = @protocol_resolver.historical_data
      lock = {
        'schema_version' => Lock::SCHEMA_VERSION,
        'generated_at' => generated_at,
        'latest_release' => latest_release,
        'latest_protocol' => latest_protocol,
        'releases' => releases,
        'protocols' => protocol_groups,
        'unique_protocols' => unique_protocols,
        'sources' => {
          'manifest' => {
            'url' => manifest_url,
            'sha256' => manifest_sha256,
            'fetched_at' => generated_at,
            'latest_release' => latest_release
          },
          'historical_releases' => {
            'path' => display_path(@historical_path),
            'sha256' => TalonPipeline.sha256_file(@historical_path),
            'min_version' => (historical_data['min_version'] || MIN_VERSION).to_s,
            'generated_at' => historical_data['generated_at']
          },
          'pinned_protocol_map' => {
            'url' => @protocol_map_url,
            'sha256' => @protocol_map_sha256,
            'used' => @protocol_resolver.pinned_used?
          }
        }
      }
      lock['fingerprint'] = Lock.fingerprint(lock)
      lock
    end

    def compare_release_times(left, right)
      parse_time(left) <=> parse_time(right)
    end

    def parse_time(value)
      return Time.at(0).utc if value.nil? || value.empty?

      Time.iso8601(value.to_s).utc
    rescue ArgumentError
      Time.at(0).utc
    end

    def compare_versions(left, right)
      Gem::Version.new(left.to_s) <=> Gem::Version.new(right.to_s)
    rescue ArgumentError
      left.to_s <=> right.to_s
    end

    def lock_versions(lock)
      releases = lock['releases']
      raise LockError, "existing lock #{@lock_path} has no releases array" unless releases.is_a?(Array)

      releases.filter_map { |release| release['version'] if release.is_a?(Hash) }
    end

    def display_path(path)
      expanded = File.expand_path(path)
      prefix = "#{REPO_ROOT}/"
      expanded.start_with?(prefix) ? expanded.delete_prefix(prefix) : path
    end
  end
end
