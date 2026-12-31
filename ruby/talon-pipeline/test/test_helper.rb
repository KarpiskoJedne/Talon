# frozen_string_literal: true

require 'minitest/autorun'
require 'stringio'
require 'tmpdir'
require 'json'
require 'digest'
require 'fileutils'
require_relative '../lib/talon_pipeline'

class FakeFetcher
  attr_reader :requests

  def initialize(responses = {})
    @responses = {}
    responses.each { |url, value| @responses[url.to_s] = value }
    @requests = []
    @mutex = Mutex.new
  end

  def fetch(url)
    url = url.to_s
    value = @mutex.synchronize do
      @requests << url
      @responses.fetch(url)
    end
    value = value.call(url) if value.respond_to?(:call)
    value.to_s.b
  end

  def count(url)
    @mutex.synchronize { @requests.count(url.to_s) }
  end
end

class SequenceFetcher
  attr_reader :requests

  def initialize(responses)
    @responses = responses.dup
    @requests = []
    @mutex = Mutex.new
  end

  def fetch(url)
    @mutex.synchronize do
      @requests << url.to_s
      value = @responses.shift
      raise TalonPipeline::FetchError, 'no more fake responses' if value.nil?
      raise value if value.is_a?(Exception)

      value.to_s.b
    end
  end
end

module PipelineTestHelpers
  def temp_dir(&block)
    Dir.mktmpdir('talon-pipeline-test', &block)
  end

  def sha1_hex(bytes)
    Digest::SHA1.hexdigest(bytes)
  end

  def sha256_hex(bytes)
    Digest::SHA256.hexdigest(bytes)
  end

  def manifest_entry(version, url:, sha1:, type: 'release', release_time: '2024-01-01T00:00:00+00:00')
    {
      'id' => version,
      'type' => type,
      'url' => url,
      'sha1' => sha1,
      'releaseTime' => release_time,
      'time' => release_time
    }
  end

  def manifest_hash(entries, latest: nil, snapshot: '24w01a')
    {
      'latest' => { 'release' => latest || entries.first&.fetch('id'), 'snapshot' => snapshot },
      'versions' => entries
    }
  end

  def metadata_hash(protocol:, id: 'release', world_version: 5141, downloads: nil)
    data = {
      'id' => id,
      'protocol_version' => protocol,
      'world_version' => world_version
    }
    data['downloads'] = downloads if downloads
    data
  end

  def metadata_response(protocol:, id: 'release', world_version: 5141, downloads: nil)
    JSON.generate(metadata_hash(protocol: protocol, id: id, world_version: world_version, downloads: downloads))
  end

  def build_fake_workspace(dir, versions: nil, downloads: nil, registry_data: nil)
    versions ||= [
      { 'version' => '26.1.2', 'protocol' => 775, 'release_time' => '2026-04-09T10:12:23+00:00' },
      { 'version' => '26.1.1', 'protocol' => 775, 'release_time' => '2026-04-01T09:06:36+00:00' },
      { 'version' => '1.9', 'protocol' => 107, 'release_time' => '2016-02-29T13:49:54+00:00' }
    ]
    responses = {}
    entries = []
    versions.each do |raw_spec|
      spec = raw_spec.transform_keys(&:to_sym)
      metadata = metadata_response(
        protocol: spec[:protocol],
        id: spec[:version],
        world_version: spec[:world_version] || 5141,
        downloads: downloads
      )
      url = "https://example.test/metadata/#{spec[:version]}.json"
      entries << manifest_entry(
        spec[:version],
        url: url,
        sha1: sha1_hex(metadata),
        release_time: spec[:release_time]
      )
      responses[url] = metadata
    end
    manifest = manifest_hash(entries)
    manifest_url = TalonPipeline::VersionSync::DEFAULT_MANIFEST_URL
    responses[manifest_url] = JSON.generate(manifest)

    cache_dir = File.join(dir, 'cache')
    lock_path = File.join(dir, 'versions.lock.json')
    pack_dir = File.join(dir, 'packs')
    fetcher = FakeFetcher.new(responses)
    downloader = TalonPipeline::Downloader.new(cache_dir: cache_dir, fetcher: fetcher, sleeper: ->(_) {}, workers: 1)
    sync = TalonPipeline::VersionSync.new(
      downloader: downloader,
      lock_path: lock_path,
      clock: -> { Time.utc(2026, 12, 31, 12, 0, 0) },
      workers: 1
    )
    result = sync.sync
    registry_path = File.join(dir, 'registry.json')
    File.write(registry_path, JSON.pretty_generate(registry_data || JSON.parse(File.read(TalonPipeline::DEFAULT_FIXTURE_PATH))))
    registry = TalonPipeline::RegistrySource.from_file(registry_path)
    builder = TalonPipeline::Builder.new(
      registry_source: registry,
      output_dir: pack_dir,
      lock_path: lock_path,
      cache_dir: cache_dir,
      clock: -> { Time.utc(2026, 12, 31, 12, 0, 0) }
    )
    build_result = builder.build_all
    {
      responses: responses,
      fetcher: fetcher,
      cache_dir: cache_dir,
      lock_path: lock_path,
      pack_dir: pack_dir,
      registry_path: registry_path,
      registry: registry,
      sync_result: result,
      build_result: build_result
    }
  end
end
