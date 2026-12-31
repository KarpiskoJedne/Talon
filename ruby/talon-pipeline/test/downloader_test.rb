# frozen_string_literal: true

require_relative 'test_helper'

class DownloaderTest < Minitest::Test
  include PipelineTestHelpers

  URL = 'https://example.test/file.bin'

  def test_atomic_write_creates_file_and_leaves_no_temp_files
    temp_dir do |dir|
      path = File.join(dir, 'nested', 'out.bin')
      TalonPipeline.atomic_write(path, "hello\x00world")
      assert_equal "hello\x00world".b, File.binread(path)
      assert_equal ['out.bin'], Dir.children(File.dirname(path))
    end
  end

  def test_atomic_write_replaces_existing_file
    temp_dir do |dir|
      path = File.join(dir, 'out.bin')
      File.binwrite(path, 'old')
      TalonPipeline.atomic_write(path, 'new')
      assert_equal 'new', File.binread(path)
    end
  end

  def test_ensure_file_downloads_verifies_sha1_then_uses_cache
    temp_dir do |dir|
      payload = 'artifact-bytes'
      fetcher = FakeFetcher.new(URL => payload)
      downloader = TalonPipeline::Downloader.new(cache_dir: dir, fetcher: fetcher, retries: 0)
      path = File.join(dir, 'artifact.bin')

      status = downloader.ensure_file(path: path, url: URL, sha1: sha1_hex(payload), label: 'artifact')
      assert_equal :downloaded, status
      assert_equal payload, File.binread(path)
      assert_equal 1, fetcher.count(URL)

      status = downloader.ensure_file(path: path, url: URL, sha1: sha1_hex(payload), label: 'artifact')
      assert_equal :cached, status
      assert_equal 1, fetcher.count(URL)
    end
  end

  def test_ensure_file_refetches_corrupt_cached_file
    temp_dir do |dir|
      payload = 'correct-bytes'
      fetcher = FakeFetcher.new(URL => payload)
      downloader = TalonPipeline::Downloader.new(cache_dir: dir, fetcher: fetcher, retries: 0)
      path = File.join(dir, 'artifact.bin')
      File.binwrite(path, 'corrupt')

      status = downloader.ensure_file(path: path, url: URL, sha1: sha1_hex(payload), label: 'artifact')
      assert_equal :downloaded, status
      assert_equal payload, File.binread(path)
    end
  end

  def test_ensure_file_rejects_sha1_mismatch_without_writing
    temp_dir do |dir|
      payload = 'tampered'
      fetcher = FakeFetcher.new(URL => payload)
      downloader = TalonPipeline::Downloader.new(cache_dir: dir, fetcher: fetcher, retries: 0)
      path = File.join(dir, 'nested', 'artifact.bin')

      error = assert_raises(TalonPipeline::IntegrityError) do
        downloader.ensure_file(path: path, url: URL, sha1: sha1_hex('expected'), label: 'artifact')
      end
      assert_match(/SHA1 mismatch/, error.message)
      refute File.exist?(path)
      refute Dir.exist?(File.dirname(path))
    end
  end

  def test_ensure_file_verifies_pinned_sha256_and_size
    temp_dir do |dir|
      payload = 'protocol-map'
      fetcher = FakeFetcher.new(URL => payload)
      downloader = TalonPipeline::Downloader.new(cache_dir: dir, fetcher: fetcher, retries: 0)
      path = File.join(dir, 'map.json')

      assert_equal :downloaded,
                   downloader.ensure_file(path: path, url: URL, sha256: sha256_hex(payload), size: payload.bytesize)

      error = assert_raises(TalonPipeline::IntegrityError) do
        downloader.ensure_file(path: File.join(dir, 'wrong-size'), url: URL, sha1: sha1_hex(payload), size: 1)
      end
      assert_match(/size mismatch/, error.message)

      error = assert_raises(TalonPipeline::IntegrityError) do
        downloader.ensure_file(path: File.join(dir, 'wrong-sha'), url: URL, sha256: sha256_hex('other'))
      end
      assert_match(/SHA256 mismatch/, error.message)
    end
  end

  def test_fetch_bytes_retries_with_exponential_backoff
    temp_dir do |dir|
      fetcher = SequenceFetcher.new([RuntimeError.new('boom-1'), RuntimeError.new('boom-2'), 'ok'])
      sleeps = []
      downloader = TalonPipeline::Downloader.new(
        cache_dir: dir,
        fetcher: fetcher,
        retries: 2,
        backoff: 0.5,
        sleeper: ->(seconds) { sleeps << seconds }
      )

      assert_equal 'ok', downloader.fetch_bytes(URL)
      assert_equal [0.5, 1.0], sleeps
      assert_equal [URL, URL, URL], fetcher.requests
    end
  end

  def test_fetch_bytes_raises_fetch_error_after_retries_exhausted
    temp_dir do |dir|
      fetcher = SequenceFetcher.new([RuntimeError.new('nope'), RuntimeError.new('nope')])
      sleeps = []
      downloader = TalonPipeline::Downloader.new(
        cache_dir: dir,
        fetcher: fetcher,
        retries: 1,
        backoff: 0.25,
        sleeper: ->(seconds) { sleeps << seconds }
      )

      error = assert_raises(TalonPipeline::FetchError) { downloader.fetch_bytes(URL) }
      assert_match(/failed to fetch/, error.message)
      assert_equal [0.25], sleeps
      assert_equal 2, fetcher.requests.length
    end
  end

  def test_fetch_manifest_always_fetches_and_parses_json
    temp_dir do |dir|
      manifest = JSON.generate({ 'latest' => { 'release' => '1.9' }, 'versions' => [] })
      fetcher = FakeFetcher.new(URL => manifest)
      downloader = TalonPipeline::Downloader.new(cache_dir: dir, fetcher: fetcher, retries: 0)

      parsed, raw = downloader.fetch_manifest(URL)
      assert_equal '1.9', parsed.dig('latest', 'release')
      assert_equal manifest, raw

      downloader.fetch_manifest(URL)
      assert_equal 2, fetcher.count(URL)
    end
  end

  def test_fetch_manifest_rejects_invalid_json
    temp_dir do |dir|
      fetcher = FakeFetcher.new(URL => 'not json')
      downloader = TalonPipeline::Downloader.new(cache_dir: dir, fetcher: fetcher, retries: 0)
      error = assert_raises(TalonPipeline::ManifestError) { downloader.fetch_manifest(URL) }
      assert_match(/could not parse/, error.message)
    end
  end

  def test_download_metadata_handles_multiple_versions_with_workers
    temp_dir do |dir|
      responses = {}
      entries = []
      %w[1.9 26.1.2].each do |version|
        body = JSON.generate({ 'id' => version, 'protocol_version' => 107 })
        url = "https://example.test/#{version}.json"
        responses[url] = body
        entries << { 'version' => version, 'url' => url, 'sha1' => sha1_hex(body) }
      end
      fetcher = FakeFetcher.new(responses)
      downloader = TalonPipeline::Downloader.new(cache_dir: dir, fetcher: fetcher, retries: 0, workers: 2)

      results = downloader.download_metadata(entries, workers: 2)
      assert_equal [:downloaded, :downloaded], results.map(&:last)
      assert File.file?(downloader.metadata_path('1.9'))
      assert File.file?(downloader.metadata_path('26.1.2'))
      assert_equal entries.length, results.length
    end
  end
end
