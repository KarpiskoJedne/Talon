# frozen_string_literal: true

require_relative 'test_helper'

class CliTest < Minitest::Test
  include PipelineTestHelpers

  MANIFEST_URL = TalonPipeline::VersionSync::DEFAULT_MANIFEST_URL

  def build_cli(fetcher: FakeFetcher.new, **options)
    stdout = StringIO.new
    stderr = StringIO.new
    cli = TalonPipeline::CLI.new(
      fetcher: fetcher,
      stdout: stdout,
      stderr: stderr,
      sleeper: ->(_) {},
      clock: -> { Time.utc(2026, 12, 31, 12, 0, 0) },
      **options
    )
    [cli, stdout, stderr]
  end

  def simple_sync_responses(include_artifact: false)
    metadata_downloads = nil
    responses = {}
    extra = {}
    if include_artifact
      client = 'client-bytes'
      metadata_downloads = {
        'client' => {
          'url' => 'https://example.test/client.jar',
          'sha1' => sha1_hex(client),
          'size' => client.bytesize
        }
      }
      responses['https://example.test/client.jar'] = client
    end
    metadata = metadata_response(protocol: 107, id: '1.9', downloads: metadata_downloads)
    url = 'https://example.test/1.9.json'
    responses[url] = metadata
    manifest = manifest_hash([manifest_entry('1.9', url: url, sha1: sha1_hex(metadata))], latest: '1.9')
    responses[MANIFEST_URL] = JSON.generate(manifest)
    [responses, extra]
  end

  def test_no_command_prints_help_and_succeeds
    cli, stdout, stderr = build_cli
    assert_equal 0, cli.run([])
    assert_empty stderr.string
    assert_includes stdout.string, 'Usage: talon-pipeline <command>'
    assert_includes stdout.string, 'sync'
    assert_includes stdout.string, 'build'
    assert_includes stdout.string, 'check'
    assert_includes stdout.string, 'snapshots'
  end

  def test_version_command_prints_repo_version
    cli, stdout, = build_cli
    assert_equal 0, cli.run(['--version'])
    assert_equal "0.1.0\n", stdout.string
  end

  def test_unknown_command_fails_with_clear_stderr
    cli, _stdout, stderr = build_cli
    assert_equal 1, cli.run(['frobnicate'])
    assert_match(/unknown command "frobnicate"/, stderr.string)
  end

  def test_sync_command_writes_lock_and_metadata_offline_with_fake_fetcher
    temp_dir do |dir|
      responses = simple_sync_responses.first
      fetcher = FakeFetcher.new(responses)
      cli, stdout, stderr = build_cli(fetcher: fetcher)
      cache = File.join(dir, 'cache')
      lock_path = File.join(dir, 'versions.lock.json')

      status = cli.run(['sync', '--cache', cache, '--lock', lock_path, '--workers', '1'])
      assert_equal 0, status, stderr.string
      assert_includes stdout.string, '[sync] wrote'
      assert_includes stdout.string, 'latest release: 1.9 (protocol 107)'
      assert_includes stdout.string, 'new releases: 1.9'
      assert_includes stdout.string, 'metadata: 1 downloaded, 0 cached'
      assert File.file?(lock_path)
      assert File.file?(File.join(cache, 'metadata', '1.9.json'))
      lock = JSON.parse(File.binread(lock_path))
      assert_equal 107, lock['latest_protocol']
      assert_equal [107], lock['unique_protocols']
    end
  end

  def test_sync_offline_option_builds_lock_from_historical_releases
    temp_dir do |dir|
      cli, stdout, stderr = build_cli
      lock_path = File.join(dir, 'versions.lock.json')
      status = cli.run(['sync', '--offline', '--lock', lock_path])
      assert_equal 0, status, stderr.string
      assert_includes stdout.string, 'latest release: 26.4.1 (protocol 779)'
      assert File.file?(lock_path)
      lock = JSON.parse(File.binread(lock_path))
      assert_equal '26.4.1', lock['latest_release']
      assert_equal 67, lock['releases'].length
      assert_equal 51, lock['unique_protocols'].length
    end
  end

  def test_sync_command_rejects_snapshots_before_network
    temp_dir do |dir|
      fetcher = FakeFetcher.new
      cli, _stdout, stderr = build_cli(fetcher: fetcher)
      status = cli.run(['sync', '--snapshots', '--cache', File.join(dir, 'cache'), '--lock', File.join(dir, 'lock.json')])
      assert_equal 1, status
      assert_match(/Snapshots are not supported/, stderr.string)
      assert_empty fetcher.requests
      refute File.exist?(File.join(dir, 'lock.json'))
    end
  end

  def test_sync_command_unknown_protocol_fails_nonzero
    temp_dir do |dir|
      pinned_body = JSON.generate([{ 'minecraftVersion' => '98.0', 'version' => 998 }])
      pinned_url = 'https://example.test/protocolVersions.json'
      manifest = manifest_hash(
        [manifest_entry('99.0', url: 'https://example.test/99.0.json', sha1: 'a' * 40)],
        latest: '99.0'
      )
      fetcher = FakeFetcher.new(MANIFEST_URL => JSON.generate(manifest), pinned_url => pinned_body)
      cli, _stdout, stderr = build_cli(
        fetcher: fetcher,
        protocol_map_url: pinned_url,
        protocol_map_sha256: sha256_hex(pinned_body)
      )
      status = cli.run(['sync', '--cache', File.join(dir, 'cache'), '--lock', File.join(dir, 'lock.json'), '--workers', '1'])
      assert_equal 1, status
      assert_match(/99\.0/, stderr.string)
      assert_match(/Refusing to guess/, stderr.string)
      refute File.exist?(File.join(dir, 'lock.json'))
    end
  end

  def test_sync_download_artifacts_flag
    temp_dir do |dir|
      responses, = simple_sync_responses(include_artifact: true)
      fetcher = FakeFetcher.new(responses)
      cli, stdout, stderr = build_cli(fetcher: fetcher)
      cache = File.join(dir, 'cache')
      status = cli.run([
                         'sync', '--cache', cache, '--lock', File.join(dir, 'lock.json'),
                         '--download-artifacts', '--workers', '1'
                       ])
      assert_equal 0, status, stderr.string
      assert_includes stdout.string, 'artifacts: 1 downloaded, 0 cached'
      assert_equal 'client-bytes', File.binread(File.join(cache, 'artifacts', '1.9', 'client.jar'))
    end
  end

  def test_build_command_uses_builtin_fixture_when_no_registry_supplied
    temp_dir do |dir|
      workspace = build_fake_workspace(dir)
      out = File.join(dir, 'cli-packs')
      cli, stdout, stderr = build_cli
      status = cli.run([
                         'build', '--lock', workspace[:lock_path], '--output', out,
                         '--cache', workspace[:cache_dir], '--fixture'
                       ])
      assert_equal 0, status, stderr.string
      assert_includes stdout.string, 'built-in minimal fixture registry'
      assert_includes stdout.string, 'NOT full Minecraft registry data'
      assert File.file?(File.join(out, 'v107.talon'))
      assert File.file?(File.join(out, 'v775.talon'))
      assert File.file?(File.join(out, 'report.json'))
    end
  end

  def test_build_command_with_registry_data_and_protocol_filter
    temp_dir do |dir|
      workspace = build_fake_workspace(dir)
      registry_path = File.join(dir, 'custom-registry.json')
      File.write(
        registry_path,
        JSON.pretty_generate(
          {
            'name' => 'custom-cli',
            'data_version' => 42,
            'blocks' => { 'minecraft:custom_block' => 123 },
            'entities' => {},
            'mechanics' => { 'custom_rule' => true }
          }
        )
      )
      out = File.join(dir, 'custom-packs')
      cli, stdout, stderr = build_cli
      status = cli.run([
                         'build', '--lock', workspace[:lock_path], '--registry-data', registry_path,
                         '--output', out, '--protocol', '107', '--cache', workspace[:cache_dir]
                       ])
      assert_equal 0, status, stderr.string
      refute_includes stdout.string, 'built-in minimal fixture registry'
      assert_equal %w[report.json v107.talon], Dir.children(out).sort
      pack = TalonPipeline::PackDecoder.decode_file(File.join(out, 'v107.talon'))
      assert_equal({ 'minecraft:custom_block' => 123 }, pack['blocks'])
      assert_equal({ 'custom_rule' => 'true' }, pack['mechanics'])
      assert_equal ['block:custom_block', 'mechanic:custom_rule'], pack['modules'].map { |mod| mod['id'] }
      assert_equal 5141, pack['data_version']
      report = JSON.parse(File.binread(File.join(out, 'report.json')))
      assert_equal false, report.dig('registry', 'fixture')
      assert_equal 'custom-cli', report.dig('registry', 'name')
    end
  end

  def test_build_command_rejects_fixture_and_registry_data_together
    temp_dir do |dir|
      workspace = build_fake_workspace(dir)
      cli, _stdout, stderr = build_cli
      status = cli.run([
                         'build', '--lock', workspace[:lock_path], '--output', File.join(dir, 'out'),
                         '--cache', workspace[:cache_dir], '--fixture', '--registry-data', workspace[:registry_path]
                       ])
      assert_equal 1, status
      assert_match(/cannot be combined/, stderr.string)
    end
  end

  def test_build_command_rejects_unknown_protocol
    temp_dir do |dir|
      workspace = build_fake_workspace(dir)
      cli, _stdout, stderr = build_cli
      status = cli.run([
                         'build', '--lock', workspace[:lock_path], '--output', File.join(dir, 'out'),
                         '--cache', workspace[:cache_dir], '--fixture', '--protocol', '999'
                       ])
      assert_equal 1, status
      assert_match(/Protocol 999 is not present in lock/, stderr.string)
    end
  end

  def test_check_command_passes_on_valid_workspace_and_fails_on_missing_pack
    temp_dir do |dir|
      workspace = build_fake_workspace(dir)
      fetcher = FakeFetcher.new
      cli, stdout, stderr = build_cli(fetcher: fetcher)
      status = cli.run(['check', '--lock', workspace[:lock_path], '--packs', workspace[:pack_dir], '--offline'])
      assert_equal 0, status, stderr.string
      assert_includes stdout.string, '[check] OK'
      assert_empty fetcher.requests

      File.delete(File.join(workspace[:pack_dir], 'v775.talon'))
      cli2, _stdout2, stderr2 = build_cli(fetcher: fetcher)
      status2 = cli2.run(['check', '--lock', workspace[:lock_path], '--packs', workspace[:pack_dir], '--offline'])
      assert_equal 1, status2
      assert_match(/missing pack file/, stderr2.string)
      assert_empty fetcher.requests
    end
  end

  def test_compile_command_with_fake_fetcher_writes_v2_pack
    temp_dir do |dir|
      metadata = metadata_response(protocol: 769, id: '1.21.4', world_version: 4189)
      version_url = 'https://example.test/1.21.4.json'
      manifest = manifest_hash(
        [manifest_entry('1.21.4', url: version_url, sha1: sha1_hex(metadata))],
        latest: '1.21.4'
      )
      fetcher = FakeFetcher.new(MANIFEST_URL => JSON.generate(manifest), version_url => metadata)
      cli, stdout, stderr = build_cli(fetcher: fetcher)
      out = File.join(dir, 'out')
      status = cli.run(['compile', '--cache', File.join(dir, 'cache'), '--output', out, '--fixture'])
      assert_equal 0, status, stderr.string
      assert_includes stdout.string, 'built-in minimal fixture registry'
      path = File.join(out, 'v769.talon')
      assert File.file?(path)
      pack = TalonPipeline::PackDecoder.decode_file(path)
      assert_equal 769, pack['protocol']
      assert_equal '1.21.4', pack['release_version']
      assert_equal 4189, pack['data_version']
      assert_equal 2, fetcher.requests.length
      assert_includes fetcher.requests, MANIFEST_URL
      assert_includes fetcher.requests, version_url
    end
  end

  def test_compile_command_resolves_protocol_from_historical_when_metadata_missing_it
    temp_dir do |dir|
      metadata = JSON.generate({ 'id' => '1.21.4' })
      version_url = 'https://example.test/1.21.4.json'
      manifest = manifest_hash(
        [manifest_entry('1.21.4', url: version_url, sha1: sha1_hex(metadata))],
        latest: '1.21.4'
      )
      fetcher = FakeFetcher.new(MANIFEST_URL => JSON.generate(manifest), version_url => metadata)
      cli, _stdout, stderr = build_cli(fetcher: fetcher)
      out = File.join(dir, 'out')
      status = cli.run(['compile', '--cache', File.join(dir, 'cache'), '--output', out, '--fixture'])
      assert_equal 0, status, stderr.string
      pack = TalonPipeline::PackDecoder.decode_file(File.join(out, 'v769.talon'))
      assert_equal 769, pack['protocol']
    end
  end

  def test_vanilla_command_validates_checked_in_manifest
    cli, stdout, stderr = build_cli
    status = cli.run(['vanilla'])
    assert_equal 0, status, stderr.string
    payload = JSON.parse(stdout.string)
    assert_equal '26.1.2', payload['version']
    assert_equal 775, payload['protocol']
    assert_equal 8283, payload['files']
    assert_equal 8283, payload['modules']
  end

  def test_vanilla_command_applies_module_overrides
    cli, stdout, stderr = build_cli
    status = cli.run(['vanilla', '--module-overrides', 'vanilla:.mcassetsroot=false'])
    assert_equal 0, status, stderr.string
    payload = JSON.parse(stdout.string)
    assert_equal 8282, payload['files']
    assert_equal 8282, payload['modules']
  end

  def test_vanilla_command_unknown_override_fails
    cli, _stdout, stderr = build_cli
    status = cli.run(['vanilla', '--module-overrides', 'vanilla:does/not/exist.json=false'])
    assert_equal 1, status
    assert_match(/unknown module vanilla:does\/not\/exist\.json/, stderr.string)
  end
end
