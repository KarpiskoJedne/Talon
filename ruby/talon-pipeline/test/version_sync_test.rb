# frozen_string_literal: true

require_relative 'test_helper'

class VersionSyncTest < Minitest::Test
  include PipelineTestHelpers

  MANIFEST_URL = TalonPipeline::VersionSync::DEFAULT_MANIFEST_URL

  def test_selects_only_release_channel_versions_at_least_1_9
    entries = [
      manifest_entry('1.8.9', url: 'u0', sha1: 'a' * 40),
      manifest_entry('1.9-pre1', url: 'u1', sha1: 'b' * 40, type: 'snapshot'),
      manifest_entry('1.9', url: 'u2', sha1: 'c' * 40),
      manifest_entry('26.5', url: 'u3', sha1: 'd' * 40, type: 'snapshot'),
      manifest_entry('26.4.1', url: 'u4', sha1: 'e' * 40)
    ]
    manifest = manifest_hash(entries, latest: '26.4.1')
    downloader = TalonPipeline::Downloader.new(cache_dir: '/tmp/unused', fetcher: FakeFetcher.new, retries: 0)
    sync = TalonPipeline::VersionSync.new(downloader: downloader)

    selected = sync.select_release_entries(manifest)
    assert_equal %w[1.9 26.4.1], selected.map { |entry| entry[:version] }
    assert_equal %w[u2 u4], selected.map { |entry| entry[:metadata_url] }
    assert_equal ['c' * 40, 'e' * 40], selected.map { |entry| entry[:metadata_sha1] }
  end

  def test_sync_offline_builds_lock_from_curated_historical_data_without_network
    temp_dir do |dir|
      # No downloader is configured: an offline sync must not touch the
      # network at all.
      sync = TalonPipeline::VersionSync.new(
        downloader: nil,
        lock_path: File.join(dir, 'lock.json'),
        clock: -> { Time.utc(2026, 1, 1) }
      )
      result = sync.sync(offline: true)
      assert_equal '26.4.1', result.lock['latest_release']
      assert_equal 779, result.lock['latest_protocol']
      assert_equal 67, result.lock['releases'].length
      assert_equal [], result.metadata_results
      assert_equal [], result.artifact_results
      manifest_source = result.lock.dig('sources', 'manifest')
      assert_match(/historical_releases\.json\z/, manifest_source['url'])
      assert_equal TalonPipeline.sha256_file(TalonPipeline::DEFAULT_HISTORICAL_PATH), manifest_source['sha256']
    end
  end

  def test_sync_fetches_fresh_manifest_every_time_and_detects_latest_change
    temp_dir do |dir|
      manifest_url = MANIFEST_URL
      responses = {}
      entries_first = []
      specs = [['1.9', 107, '2016-02-29T13:49:54+00:00'], ['1.20.4', 765, '2023-12-07T12:56:20+00:00']]
      specs.each do |version, protocol, time|
        body = metadata_response(protocol: protocol, id: version)
        url = "https://example.test/#{version}.json"
        responses[url] = body
        entries_first << manifest_entry(version, url: url, sha1: sha1_hex(body), release_time: time)
      end
      state = { body: JSON.generate(manifest_hash([entries_first[0]], latest: '1.9')) }
      responses[manifest_url] = ->(_url) { state[:body] }
      fetcher = FakeFetcher.new(responses)
      lock_path = File.join(dir, 'lock.json')
      downloader = TalonPipeline::Downloader.new(
        cache_dir: File.join(dir, 'cache'), fetcher: fetcher, retries: 0, sleeper: ->(_) {}, workers: 1
      )
      sync = TalonPipeline::VersionSync.new(downloader: downloader, lock_path: lock_path, clock: -> { Time.utc(2026, 1, 1) })

      first = sync.sync
      assert_equal '1.9', first.lock['latest_release']
      assert_equal ['1.9'], first.new_releases

      state[:body] = JSON.generate(manifest_hash(entries_first, latest: '1.20.4'))
      second = sync.sync
      assert_equal '1.20.4', second.lock['latest_release']
      assert_equal 765, second.lock['latest_protocol']
      assert_equal ['1.20.4'], second.new_releases
      assert_equal 2, fetcher.count(manifest_url)
      persisted = JSON.parse(File.binread(lock_path))
      assert_equal '1.20.4', persisted['latest_release']
    end
  end

  def test_resolves_unknown_newer_release_from_pinned_protocol_map_and_caches_it
    temp_dir do |dir|
      historical = File.join(dir, 'historical.json')
      File.write(historical, JSON.generate({ 'min_version' => '1.9', 'releases' => [] }))
      pinned_body = JSON.generate([{ 'minecraftVersion' => '99.0', 'version' => 999, 'releaseDate' => '2030-01-01' }])
      pinned_sha = sha256_hex(pinned_body)
      pinned_url = 'https://example.test/protocolVersions.json'
      metadata = metadata_response(protocol: 999, id: '99.0')
      metadata_url = 'https://example.test/99.0.json'
      manifest = manifest_hash(
        [manifest_entry('99.0', url: metadata_url, sha1: sha1_hex(metadata), release_time: '2030-01-01T00:00:00+00:00')],
        latest: '99.0'
      )
      fetcher = FakeFetcher.new(
        MANIFEST_URL => JSON.generate(manifest),
        pinned_url => pinned_body,
        metadata_url => metadata
      )
      downloader = TalonPipeline::Downloader.new(
        cache_dir: File.join(dir, 'cache'), fetcher: fetcher, retries: 0, sleeper: ->(_) {}, workers: 1
      )
      lock_path = File.join(dir, 'lock.json')
      sync = TalonPipeline::VersionSync.new(
        downloader: downloader,
        lock_path: lock_path,
        historical_path: historical,
        protocol_map_url: pinned_url,
        protocol_map_sha256: pinned_sha,
        clock: -> { Time.utc(2026, 12, 31) }
      )

      result = sync.sync
      assert_equal 999, result.lock['latest_protocol']
      assert_equal 999, result.lock['releases'].first['protocol']
      assert_equal true, result.lock.dig('sources', 'pinned_protocol_map', 'used')
      assert_equal pinned_sha, result.lock.dig('sources', 'pinned_protocol_map', 'sha256')
      assert_equal 1, fetcher.count(pinned_url)

      sync.sync
      assert_equal 1, fetcher.count(pinned_url), 'valid cached pinned map should not be refetched'
      assert_equal 2, fetcher.count(MANIFEST_URL), 'manifest must still be fetched fresh'
    end
  end

  def test_unknown_release_missing_from_pinned_map_fails_actionably_without_lock
    temp_dir do |dir|
      historical = File.join(dir, 'historical.json')
      File.write(historical, JSON.generate({ 'min_version' => '1.9', 'releases' => [] }))
      pinned_body = JSON.generate([{ 'minecraftVersion' => '98.0', 'version' => 998 }])
      pinned_url = 'https://example.test/protocolVersions.json'
      manifest = manifest_hash(
        [manifest_entry('99.0', url: 'https://example.test/99.0.json', sha1: 'a' * 40)],
        latest: '99.0'
      )
      fetcher = FakeFetcher.new(MANIFEST_URL => JSON.generate(manifest), pinned_url => pinned_body)
      downloader = TalonPipeline::Downloader.new(
        cache_dir: File.join(dir, 'cache'), fetcher: fetcher, retries: 0, sleeper: ->(_) {}, workers: 1
      )
      lock_path = File.join(dir, 'lock.json')
      sync = TalonPipeline::VersionSync.new(
        downloader: downloader,
        lock_path: lock_path,
        historical_path: historical,
        protocol_map_url: pinned_url,
        protocol_map_sha256: sha256_hex(pinned_body)
      )

      error = assert_raises(TalonPipeline::UnknownProtocolError) { sync.sync }
      assert_match(/99\.0/, error.message)
      assert_match(/Refusing to guess/, error.message)
      refute File.exist?(lock_path)
    end
  end

  def test_unknown_release_fails_when_pinned_map_cannot_be_fetched
    temp_dir do |dir|
      historical = File.join(dir, 'historical.json')
      File.write(historical, JSON.generate({ 'min_version' => '1.9', 'releases' => [] }))
      manifest = manifest_hash(
        [manifest_entry('99.0', url: 'https://example.test/99.0.json', sha1: 'a' * 40)],
        latest: '99.0'
      )
      pinned_url = 'https://example.test/missing-protocol-map.json'
      fetcher = FakeFetcher.new(MANIFEST_URL => JSON.generate(manifest))
      downloader = TalonPipeline::Downloader.new(
        cache_dir: File.join(dir, 'cache'), fetcher: fetcher, retries: 0, sleeper: ->(_) {}, workers: 1
      )
      sync = TalonPipeline::VersionSync.new(
        downloader: downloader,
        lock_path: File.join(dir, 'lock.json'),
        historical_path: historical,
        protocol_map_url: pinned_url
      )

      error = assert_raises(TalonPipeline::UnknownProtocolError) { sync.sync }
      assert_match(/pinned protocol map could not be fetched/, error.message)
      assert_match(/Refusing to guess/, error.message)
      refute File.exist?(File.join(dir, 'lock.json'))
    end
  end

  def test_groups_releases_sharing_protocol_with_latest_release_as_canonical
    temp_dir do |dir|
      responses = {}
      entries = []
      specs = [
        ['26.1', '2026-03-24T12:11:04+00:00'],
        ['26.1.2', '2026-04-09T10:12:23+00:00'],
        ['26.1.1', '2026-04-01T09:06:36+00:00']
      ]
      specs.each do |version, time|
        body = metadata_response(protocol: 775, id: version)
        url = "https://example.test/#{version}.json"
        responses[url] = body
        entries << manifest_entry(version, url: url, sha1: sha1_hex(body), release_time: time)
      end
      responses[MANIFEST_URL] = JSON.generate(manifest_hash(entries, latest: '26.1.2'))
      fetcher = FakeFetcher.new(responses)
      downloader = TalonPipeline::Downloader.new(
        cache_dir: File.join(dir, 'cache'), fetcher: fetcher, retries: 0, sleeper: ->(_) {}, workers: 1
      )
      sync = TalonPipeline::VersionSync.new(
        downloader: downloader,
        lock_path: File.join(dir, 'lock.json'),
        clock: -> { Time.utc(2026, 12, 31) }
      )
      lock = sync.sync.lock

      assert_equal %w[26.1.2 26.1.1 26.1], lock['releases'].map { |r| r['version'] }
      assert_equal [true, false, false], lock['releases'].map { |r| r['canonical'] }
      assert_equal ['26.1.1', '26.1'], lock['releases'].first['aliases']
      assert_equal ['26.1.2', '26.1'], lock['releases'][1]['aliases']
      assert_equal [775], lock['unique_protocols']
      assert_equal(
        [
          {
            'protocol' => 775,
            'canonical_release' => '26.1.2',
            'releases' => %w[26.1.2 26.1.1 26.1],
            'aliases' => %w[26.1.1 26.1]
          }
        ],
        lock['protocols']
      )
      assert_equal '26.1.2', lock['latest_release']
      assert_equal 775, lock['latest_protocol']
    end
  end

  def test_lock_records_provenance_fingerprint_and_all_manifest_fields
    temp_dir do |dir|
      workspace = build_fake_workspace(dir)
      lock = workspace[:sync_result].lock
      manifest = JSON.parse(workspace[:responses][MANIFEST_URL])

      assert_equal 1, lock['schema_version']
      assert_equal '2026-12-31T12:00:00Z', lock['generated_at']
      assert_equal '26.1.2', lock['latest_release']
      assert_equal 775, lock['latest_protocol']
      assert_equal [107, 775], lock['unique_protocols']
      assert_equal %w[1.9 26.1.1 26.1.2], lock['releases'].map { |r| r['version'] }.sort

      allowed_keys = %w[version protocol release_time metadata_url metadata_sha1 canonical aliases]
      lock['releases'].each do |release|
        assert_equal allowed_keys.sort, release.keys.sort
        assert_kind_of Integer, release['protocol']
        assert_match(/\A[0-9a-f]{40}\z/, release['metadata_sha1'])
        assert_match(%r{\Ahttps://}, release['metadata_url'])
      end
      assert_equal(
        manifest['versions'].map { |entry| entry['sha1'] }.sort,
        lock['releases'].map { |release| release['metadata_sha1'] }.sort
      )

      sources = lock['sources']
      assert_equal MANIFEST_URL, sources.dig('manifest', 'url')
      assert_equal sha256_hex(workspace[:responses][MANIFEST_URL]), sources.dig('manifest', 'sha256')
      assert_equal '2026-12-31T12:00:00Z', sources.dig('manifest', 'fetched_at')
      assert_equal 'data/protocol/historical_releases.json', sources.dig('historical_releases', 'path')
      assert_match(/\A[0-9a-f]{64}\z/, sources.dig('historical_releases', 'sha256'))
      assert_equal TalonPipeline::ProtocolResolver::PINNED_PROTOCOL_MAP_URL, sources.dig('pinned_protocol_map', 'url')
      assert_equal TalonPipeline::ProtocolResolver::PINNED_PROTOCOL_MAP_SHA256,
                   sources.dig('pinned_protocol_map', 'sha256')
      assert_equal false, sources.dig('pinned_protocol_map', 'used')

      assert_match(/\A[0-9a-f]{64}\z/, lock['fingerprint'])
      assert_equal TalonPipeline::Lock.fingerprint(lock), lock['fingerprint']
    end
  end

  def test_detects_new_releases_against_existing_lock
    temp_dir do |dir|
      manifest_url = MANIFEST_URL
      responses = {}
      entries = []
      specs = [['1.9', 107, '2016-02-29T13:49:54+00:00'], ['1.20.4', 765, '2023-12-07T12:56:20+00:00']]
      specs.each do |version, protocol, time|
        body = metadata_response(protocol: protocol, id: version)
        url = "https://example.test/#{version}.json"
        responses[url] = body
        entries << manifest_entry(version, url: url, sha1: sha1_hex(body), release_time: time)
      end
      state = { body: JSON.generate(manifest_hash([entries[0]], latest: '1.9')) }
      responses[manifest_url] = ->(_url) { state[:body] }
      fetcher = FakeFetcher.new(responses)
      downloader = TalonPipeline::Downloader.new(
        cache_dir: File.join(dir, 'cache'), fetcher: fetcher, retries: 0, sleeper: ->(_) {}, workers: 1
      )
      sync = TalonPipeline::VersionSync.new(
        downloader: downloader,
        lock_path: File.join(dir, 'lock.json'),
        clock: -> { Time.utc(2026, 12, 31) }
      )

      first = sync.sync
      assert_equal ['1.9'], first.new_releases
      assert_empty first.removed_releases

      second = sync.sync
      assert_empty second.new_releases
      assert_empty second.removed_releases

      state[:body] = JSON.generate(manifest_hash(entries, latest: '1.20.4'))
      third = sync.sync
      assert_equal ['1.20.4'], third.new_releases
      assert_empty third.removed_releases
    end
  end

  def test_downloads_missing_metadata_refetches_corrupt_and_reuses_valid_cache
    temp_dir do |dir|
      workspace = build_fake_workspace(dir)
      result = workspace[:sync_result]
      assert_equal 3, result.downloaded_metadata_count
      assert_equal 0, result.cached_metadata_count
      %w[1.9 26.1.2 26.1.1].each do |version|
        path = File.join(workspace[:cache_dir], 'metadata', "#{version}.json")
        assert File.file?(path), "expected cached metadata for #{version}"
        assert_equal sha1_hex(File.binread(path)), sha1_hex(workspace[:responses]["https://example.test/metadata/#{version}.json"])
      end

      # Second sync with identical manifest: everything should come from cache,
      # except the fresh manifest request.
      fetcher = FakeFetcher.new(workspace[:responses])
      downloader = TalonPipeline::Downloader.new(
        cache_dir: workspace[:cache_dir], fetcher: fetcher, retries: 0, sleeper: ->(_) {}, workers: 1
      )
      sync = TalonPipeline::VersionSync.new(
        downloader: downloader,
        lock_path: workspace[:lock_path],
        clock: -> { Time.utc(2026, 12, 31, 12, 0, 0) }
      )
      second = sync.sync
      assert_equal 0, second.downloaded_metadata_count
      assert_equal 3, second.cached_metadata_count
      assert_equal 1, fetcher.count(MANIFEST_URL)
      assert_equal 0, fetcher.count('https://example.test/metadata/1.9.json')

      File.binwrite(File.join(workspace[:cache_dir], 'metadata', '1.9.json'), 'corrupt')
      fetcher2 = FakeFetcher.new(workspace[:responses])
      downloader2 = TalonPipeline::Downloader.new(
        cache_dir: workspace[:cache_dir], fetcher: fetcher2, retries: 0, sleeper: ->(_) {}, workers: 1
      )
      third = TalonPipeline::VersionSync.new(
        downloader: downloader2,
        lock_path: workspace[:lock_path],
        clock: -> { Time.utc(2026, 12, 31, 12, 0, 0) }
      ).sync
      assert_equal 1, third.downloaded_metadata_count
      assert_equal 2, third.cached_metadata_count
      assert_equal 1, fetcher2.count('https://example.test/metadata/1.9.json')
      assert_equal workspace[:responses]['https://example.test/metadata/1.9.json'],
                   File.binread(File.join(workspace[:cache_dir], 'metadata', '1.9.json'))
    end
  end

  def test_metadata_sha1_mismatch_fails_and_does_not_write_lock_or_file
    temp_dir do |dir|
      metadata = metadata_response(protocol: 107, id: '1.9')
      url = 'https://example.test/1.9.json'
      manifest = manifest_hash(
        [manifest_entry('1.9', url: url, sha1: sha1_hex('different'))],
        latest: '1.9'
      )
      fetcher = FakeFetcher.new(MANIFEST_URL => JSON.generate(manifest), url => metadata)
      downloader = TalonPipeline::Downloader.new(
        cache_dir: File.join(dir, 'cache'), fetcher: fetcher, retries: 0, sleeper: ->(_) {}, workers: 1
      )
      lock_path = File.join(dir, 'lock.json')
      sync = TalonPipeline::VersionSync.new(downloader: downloader, lock_path: lock_path)

      error = assert_raises(TalonPipeline::IntegrityError) { sync.sync }
      assert_match(/SHA1 mismatch/, error.message)
      refute File.exist?(lock_path)
      refute File.exist?(File.join(dir, 'cache', 'metadata', '1.9.json'))
    end
  end

  def test_download_artifacts_downloads_client_and_server_only
    temp_dir do |dir|
      client = 'client-jar-bytes'
      server = 'server-jar-bytes'
      metadata = metadata_response(
        protocol: 107,
        id: '1.9',
        downloads: {
          'client' => { 'url' => 'https://example.test/client.jar', 'sha1' => sha1_hex(client), 'size' => client.bytesize },
          'server' => { 'url' => 'https://example.test/server.jar', 'sha1' => sha1_hex(server), 'size' => server.bytesize },
          'client_mappings' => { 'url' => 'https://example.test/client.txt', 'sha1' => 'a' * 40 },
          'windows_server' => { 'url' => 'https://example.test/windows.zip', 'sha1' => 'b' * 40 }
        }
      )
      url = 'https://example.test/1.9.json'
      manifest = manifest_hash(
        [manifest_entry('1.9', url: url, sha1: sha1_hex(metadata))],
        latest: '1.9'
      )
      fetcher = FakeFetcher.new(
        MANIFEST_URL => JSON.generate(manifest),
        url => metadata,
        'https://example.test/client.jar' => client,
        'https://example.test/server.jar' => server
      )
      downloader = TalonPipeline::Downloader.new(
        cache_dir: File.join(dir, 'cache'), fetcher: fetcher, retries: 0, sleeper: ->(_) {}, workers: 1
      )
      result = TalonPipeline::VersionSync.new(
        downloader: downloader,
        lock_path: File.join(dir, 'lock.json'),
        clock: -> { Time.utc(2026, 12, 31) }
      ).sync(download_artifacts: true)

      assert_equal 2, result.artifact_results.length
      assert_equal 2, result.downloaded_artifact_count
      client_path = File.join(dir, 'cache', 'artifacts', '1.9', 'client.jar')
      server_path = File.join(dir, 'cache', 'artifacts', '1.9', 'server.jar')
      assert_equal client, File.binread(client_path)
      assert_equal server, File.binread(server_path)
      assert_equal 1, fetcher.count('https://example.test/client.jar')
      assert_equal 1, fetcher.count('https://example.test/server.jar')
      refute File.exist?(File.join(dir, 'cache', 'artifacts', '1.9', 'windows.zip'))
      refute_includes fetcher.requests, 'https://example.test/client.txt'
      assert File.file?(File.join(dir, 'lock.json'))
    end
  end

  def test_artifacts_are_not_downloaded_by_default
    temp_dir do |dir|
      metadata = metadata_response(
        protocol: 107,
        id: '1.9',
        downloads: {
          'client' => { 'url' => 'https://example.test/client.jar', 'sha1' => 'a' * 40 }
        }
      )
      url = 'https://example.test/1.9.json'
      manifest = manifest_hash([manifest_entry('1.9', url: url, sha1: sha1_hex(metadata))], latest: '1.9')
      fetcher = FakeFetcher.new(MANIFEST_URL => JSON.generate(manifest), url => metadata)
      downloader = TalonPipeline::Downloader.new(
        cache_dir: File.join(dir, 'cache'), fetcher: fetcher, retries: 0, sleeper: ->(_) {}, workers: 1
      )
      result = TalonPipeline::VersionSync.new(
        downloader: downloader,
        lock_path: File.join(dir, 'lock.json')
      ).sync

      assert_empty result.artifact_results
      assert_equal 0, fetcher.count('https://example.test/client.jar')
      refute Dir.exist?(File.join(dir, 'cache', 'artifacts'))
    end
  end

  def test_artifact_sha1_mismatch_fails_and_does_not_write_artifact_or_lock
    temp_dir do |dir|
      metadata = metadata_response(
        protocol: 107,
        id: '1.9',
        downloads: {
          'client' => { 'url' => 'https://example.test/client.jar', 'sha1' => sha1_hex('expected') }
        }
      )
      url = 'https://example.test/1.9.json'
      manifest = manifest_hash([manifest_entry('1.9', url: url, sha1: sha1_hex(metadata))], latest: '1.9')
      fetcher = FakeFetcher.new(
        MANIFEST_URL => JSON.generate(manifest),
        url => metadata,
        'https://example.test/client.jar' => 'tampered'
      )
      downloader = TalonPipeline::Downloader.new(
        cache_dir: File.join(dir, 'cache'), fetcher: fetcher, retries: 0, sleeper: ->(_) {}, workers: 1
      )
      lock_path = File.join(dir, 'lock.json')
      sync = TalonPipeline::VersionSync.new(downloader: downloader, lock_path: lock_path)

      error = assert_raises(TalonPipeline::IntegrityError) { sync.sync(download_artifacts: true) }
      assert_match(/SHA1 mismatch/, error.message)
      refute File.exist?(File.join(dir, 'cache', 'artifacts', '1.9', 'client.jar'))
      refute File.exist?(lock_path)
    end
  end

  def test_default_pinned_protocol_map_sha256_is_pinned
    assert_equal 'd140d92be9b9f0d75094cb3f544053f165a67c15cc35e45da910195cd8badd59',
                 TalonPipeline::ProtocolResolver::PINNED_PROTOCOL_MAP_SHA256
    assert_equal 'https://raw.githubusercontent.com/PrismarineJS/minecraft-data/' \
                 '0472b895985a7be903a86dfd8ce814c1edb8d8d2/data/pc/common/protocolVersions.json',
                 TalonPipeline::ProtocolResolver::PINNED_PROTOCOL_MAP_URL
  end
end
