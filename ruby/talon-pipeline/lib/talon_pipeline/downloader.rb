# frozen_string_literal: true

require 'digest'
require 'fileutils'
require 'json'

module TalonPipeline
  # Cache-aware downloader with SHA verification, atomic writes, and retries
  # with exponential backoff. It never serves the version manifest from cache.
  class Downloader
    attr_reader :cache_dir, :fetcher, :retries, :backoff

    def initialize(cache_dir: DEFAULT_CACHE_DIR, fetcher: HttpFetcher.new, retries: 3, backoff: 0.5,
                   sleeper: ->(seconds) { sleep(seconds) }, workers: 4)
      @cache_dir = File.expand_path(cache_dir)
      @fetcher = fetcher
      @retries = Integer(retries)
      @backoff = Float(backoff)
      @sleeper = sleeper
      @workers = Integer(workers)
    end

    def metadata_path(version)
      File.join(@cache_dir, 'metadata', "#{safe_name(version)}.json")
    end

    def artifact_path(version, filename)
      File.join(@cache_dir, 'artifacts', safe_name(version), filename)
    end

    def protocol_map_path
      File.join(@cache_dir, 'protocols', 'protocolVersions.json')
    end

    # Always performs a fresh network request; the manifest is never read from
    # a cache file.
    def fetch_manifest(manifest_url)
      raw = fetch_bytes(manifest_url)
      parsed = JSON.parse(raw)
      unless parsed.is_a?(Hash)
        raise ManifestError, "Minecraft version manifest at #{manifest_url} is not a JSON object"
      end

      [parsed, raw]
    rescue JSON::ParserError => e
      raise ManifestError, "could not parse Minecraft version manifest: #{e.message}"
    end

    def fetch_bytes(url)
      attempts = @retries + 1
      attempts.times do |attempt|
        begin
          return @fetcher.fetch(url).to_s.b
        rescue StandardError => e
          raise FetchError, "failed to fetch #{url}: #{e.message}" if attempt >= @retries

          @sleeper.call(@backoff * (2**attempt))
        end
      end
    end

    # Ensures path exists with the expected digest. Existing cache entries are
    # verified and reused; corrupt or missing entries are downloaded atomically.
    def ensure_file(path:, url:, label: nil, sha1: nil, sha256: nil, size: nil)
      label ||= url
      if File.file?(path)
        return :cached if expected_digest_valid?(path, sha1: sha1, sha256: sha256, size: size)

        File.delete(path)
      end

      bytes = fetch_bytes(url)
      verify_bytes!(bytes, label: label, url: url, sha1: sha1, sha256: sha256, size: size)
      TalonPipeline.atomic_write(path, bytes)
      :downloaded
    end

    def download_metadata(entries, workers: @workers)
      download_batch(entries, workers: workers) do |entry|
        version = entry.fetch('version', entry['id'])
        path = metadata_path(version)
        status = ensure_file(
          path: path,
          url: entry.fetch('url', entry['metadata_url']),
          sha1: entry.fetch('sha1', entry['metadata_sha1']),
          label: "metadata for #{version}"
        )
        [path, status]
      end
    end

    def download_artifacts(entries, workers: @workers)
      results = []
      entries.each do |entry|
        version = entry.fetch('version', entry['id'])
        metadata_file = metadata_path(version)
        unless File.file?(metadata_file)
          raise FetchError, "metadata for #{version} is not cached at #{metadata_file}; sync metadata first"
        end

        metadata = JSON.parse(File.binread(metadata_file))
        downloads = metadata['downloads']
        next unless downloads.is_a?(Hash)

        %w[client server].each do |kind|
          artifact = downloads[kind]
          next unless artifact.is_a?(Hash) && artifact['url']

          sha1 = artifact['sha1']
          raise IntegrityError, "version metadata for #{version} has no sha1 for #{kind} artifact" if sha1.to_s.empty?

          path = artifact_path(version, "#{kind}.jar")
          status = ensure_file(
            path: path,
            url: artifact.fetch('url'),
            sha1: sha1,
            size: artifact['size'],
            label: "#{kind} artifact for #{version}"
          )
          results << { version: version, kind: kind, path: path, status: status }
        end
      end
      results
    rescue JSON::ParserError => e
      raise ManifestError, "could not parse cached version metadata: #{e.message}"
    end

    def verify_bytes!(bytes, label:, url: nil, sha1: nil, sha256: nil, size: nil)
      if size && bytes.bytesize != Integer(size)
        raise IntegrityError,
              "size mismatch for #{label} from #{url}: expected #{size}, got #{bytes.bytesize}"
      end

      if sha1 && TalonPipeline.sha1_bytes(bytes) != sha1.to_s.downcase
        raise IntegrityError,
              "SHA1 mismatch for #{label} from #{url}: expected #{sha1}, got #{TalonPipeline.sha1_bytes(bytes)}"
      end

      if sha256 && TalonPipeline.sha256_bytes(bytes) != sha256.to_s.downcase
        raise IntegrityError,
              "SHA256 mismatch for #{label} from #{url}: expected #{sha256}, got #{TalonPipeline.sha256_bytes(bytes)}"
      end
    end

    private

    def expected_digest_valid?(path, sha1:, sha256:, size:)
      return false if size && File.size(path) != Integer(size)
      return false if sha1 && TalonPipeline.sha1_file(path) != sha1.to_s.downcase
      return false if sha256 && TalonPipeline.sha256_file(path) != sha256.to_s.downcase

      !(sha1.nil? && sha256.nil? && size.nil?)
    end

    def safe_name(value)
      name = value.to_s
      raise FormatError, "unsafe cache name #{name.inspect}" if name.empty? || name.include?('/') || name.include?('..')

      name
    end

    def download_batch(entries, workers:)
      return [] if entries.empty?

      worker_count = [[Integer(workers), 1].max, entries.length].min
      work = Queue.new
      entries.each_with_index { |entry, index| work << [entry, index] }
      results = Array.new(entries.length)
      errors = Queue.new
      mutex = Mutex.new

      threads = Array.new(worker_count) do
        Thread.new do
          loop do
            item = begin
              work.pop(true)
            rescue ThreadError
              break
            end
            entry, index = item
            begin
              value = yield(entry)
              mutex.synchronize { results[index] = value }
            rescue StandardError => e
              errors << e
            end
          end
        end
      end
      threads.each(&:join)
      raise errors.pop unless errors.empty?

      results
    end
  end
end
