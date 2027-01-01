# frozen_string_literal: true

require_relative 'test_helper'

class EmptyDescriptorBuilder
  def self.build(_registry, _options = {})
    []
  end
end

class RegistryBuilderTest < Minitest::Test
  include PipelineTestHelpers

  def test_minecraft_1_20_4_registry_fixture_loads_registries
    registry = TalonPipeline::RegistrySource.minecraft_1_20_4_fixture
    assert_equal true, registry.fixture
    assert_equal 765, registry.min_protocol
    assert_equal 765, registry.max_protocol
    assert_equal 3700, registry.data_version
    assert_equal 15, registry.blocks.length
    assert_equal 9, registry.blocks.fetch('minecraft:grass_block')
    assert_equal 120, registry.entities.fetch('minecraft:zombie')['id']
    assert_equal %w[
      minecraft:trim_pattern minecraft:trim_material minecraft:chat_type
      minecraft:dimension_type minecraft:damage_type minecraft:worldgen/biome
    ], registry.registries.map { |item| item['name'] }
    assert_equal 145, registry.registries.sum { |item| item['entries'].length }
    dimension_types = registry.registries.find { |item| item['name'] == 'minecraft:dimension_type' }
    overworld = dimension_types['entries'].first
    assert_equal 'minecraft:overworld', overworld['name']
    assert_equal 0x0a, overworld['nbt'].getbyte(0)
    assert_equal 6, registry.counts['registries']
    assert_equal 145, registry.counts['registry_entries']
  end

  def test_pack_hash_excludes_modules_disabled_by_module_overrides
    data = JSON.parse(File.read(TalonPipeline::DEFAULT_FIXTURE_PATH))
    data['module_overrides'] = { 'mechanic:gravity' => false }
    registry = TalonPipeline::RegistrySource.from_hash(data)
    pack = TalonPipeline::Builder.pack_hash(
      registry_source: registry,
      protocol: 107,
      release_version: '1.9',
      data_version: registry.data_version
    )
    ids = pack['modules'].map { |mod| mod['id'] }
    refute_includes ids, 'mechanic:gravity'
    assert_includes ids, 'mechanic:wood_decay'
    # The opt-out module's data entry is dropped as well, so data and
    # module descriptors stay in sync.
    refute_includes pack['mechanics'].keys, 'gravity'
    assert_equal %w[wood_decay zombie_ai].sort, pack['mechanics'].keys.sort
  end

  def test_pack_hash_keeps_only_modules_supported_by_pack_protocol
    registry = TalonPipeline::RegistrySource.from_hash(
      {
        'name' => 'range',
        'protocol_range' => { 'min' => 500, 'max' => 600 },
        'blocks' => { 'minecraft:stone' => 1 },
        'entities' => { 'minecraft:zombie' => { 'id' => 10 } },
        'mechanics' => { 'gravity' => 0.08 },
        'modules' => {
          'mob:zombie' => { 'min_protocol' => 700, 'max_protocol' => 779 }
        }
      },
      fixture: false
    )
    pack = TalonPipeline::Builder.pack_hash(
      registry_source: registry,
      protocol: 765,
      release_version: '1.20.4',
      data_version: 0
    )
    # The default range (500..600) does not contain protocol 765, so
    # blocks and mechanics are dropped; the zombie module (700..779)
    # does contain it.
    assert_equal({}, pack['blocks'])
    assert_equal ['minecraft:zombie'], pack['entities'].keys
    assert_equal({}, pack['mechanics'])
    assert_equal ['mob:zombie'], pack['modules'].map { |mod| mod['id'] }
    assert_equal 765, pack['protocol']

    # With a protocol inside the default range, blocks and mechanics are
    # kept but the zombie module (700..779) is still out of range.
    pack = TalonPipeline::Builder.pack_hash(
      registry_source: registry,
      protocol: 600,
      release_version: '1.9',
      data_version: 0
    )
    assert_equal ['minecraft:stone'], pack['blocks'].keys
    assert_equal({}, pack['entities'])
    assert_equal ['block:stone', 'mechanic:gravity'], pack['modules'].map { |mod| mod['id'] }
  end

  def test_registry_source_rejects_invalid_registries
    error = assert_raises(TalonPipeline::RegistryError) do
      TalonPipeline::RegistrySource.from_hash({ 'registries' => 'nope' })
    end
    assert_match(/must be an array/, error.message)

    error = assert_raises(TalonPipeline::RegistryError) do
      TalonPipeline::RegistrySource.from_hash(
        { 'registries' => [{ 'name' => 'minecraft:test', 'entries' => [{ 'name' => 'a', 'nbt_base64' => '***' }] }] }
      )
    end
    assert_match(/invalid base64 NBT/, error.message)

    error = assert_raises(TalonPipeline::RegistryError) do
      TalonPipeline::RegistrySource.from_hash(
        { 'registries' => [{ 'name' => 'minecraft:test', 'entries' => [{ 'name' => 'a', 'nbt_base64' => ['AA=='].pack('m0') }] }] }
      )
    end
    assert_match(/compound tag/, error.message)
  end

  def test_minimal_fixture_is_explicitly_a_fixture
    registry = TalonPipeline::RegistrySource.minimal_fixture
    assert_equal true, registry.fixture
    assert_equal 'minimal-fixture', registry.name
    assert_match(/NOT full Minecraft registry data/, registry.description)
    assert_match(/NOT full Minecraft registry data/, registry.to_report['description'])
    assert_equal(
      {
        'minecraft:air' => 0,
        'minecraft:stone' => 1,
        'minecraft:dirt' => 2,
        'minecraft:grass_block' => 3,
        'minecraft:oak_log' => 4,
        'minecraft:oak_wood' => 5,
        'minecraft:oak_leaves' => 6
      },
      registry.blocks
    )
    assert_equal 70, registry.entities.fetch('minecraft:zombie')['id']
    assert_equal(-1, registry.entities.fetch('minecraft:player')['id'])
    assert_equal({ 'gravity' => 0.08, 'zombie_ai' => 'pathfind_direct', 'wood_decay' => true }, registry.mechanics)
  end

  def test_generates_a_module_descriptor_for_every_registry_entry
    registry = TalonPipeline::RegistrySource.minimal_fixture
    descriptors = TalonPipeline::DescriptorBuilder.build(registry)
    by_id = descriptors.to_h { |descriptor| [descriptor['id'], descriptor] }

    expected_ids = %w[
      block:air block:dirt block:grass_block block:oak_leaves block:oak_log block:oak_wood block:stone
      mechanic:gravity mechanic:wood_decay mechanic:zombie_ai
      mob:player mob:zombie
    ]
    assert_equal expected_ids, descriptors.map { |descriptor| descriptor['id'] }.sort

    registry.blocks.each_key do |name|
      id = "block:#{name.split(':').last}"
      descriptor = by_id.fetch(id)
      assert_equal 'block', descriptor['kind']
      assert_equal name, descriptor['display_name']
      assert_equal 107, descriptor['min_protocol']
      assert_equal 0xFFFF_FFFF, descriptor['max_protocol']
      assert_equal true, descriptor['default_enabled']
      assert_equal false, descriptor['live_toggle']
      assert_equal 'generated', descriptor['behavior']
      assert_empty descriptor['dependencies']
      assert_empty descriptor['conflicts']
      assert_equal 'block:generic', descriptor['native_component']
      assert_nil descriptor['config_schema']
    end

    registry.entities.each_key do |name|
      id = "mob:#{name.split(':').last}"
      descriptor = by_id.fetch(id)
      assert_equal 'mob', descriptor['kind']
      assert_equal name, descriptor['display_name']
      assert_equal 'generated', descriptor['behavior']
      assert_equal true, descriptor['default_enabled']
      assert_equal false, descriptor['live_toggle']
      assert_equal 'mob:generic', descriptor['native_component']
      assert_nil descriptor['config_schema']
    end

    %w[zombie_ai wood_decay].each do |mechanic|
      descriptor = by_id.fetch("mechanic:#{mechanic}")
      assert_equal 'mechanic', descriptor['kind']
      assert_equal mechanic, descriptor['display_name']
      assert_equal true, descriptor['default_enabled']
      assert_equal false, descriptor['live_toggle']
      assert_equal 'generated', descriptor['behavior']
      assert_nil descriptor['native_component']
      assert_nil descriptor['config_schema']
    end

    gravity = by_id.fetch('mechanic:gravity')
    assert_equal 'mechanic', gravity['kind']
    assert_equal true, gravity['default_enabled']
    assert_equal true, gravity['live_toggle']
    assert_equal 'partial', gravity['behavior']
    assert_equal(
      {
        'type' => 'object',
        'properties' => {
          'multiplier' => {
            'type' => 'number',
            'default' => 0.08
          }
        }
      },
      gravity['config_schema']
    )

    stone = by_id.fetch('block:stone')
    assert_equal 'block', stone['kind']
    assert_equal true, stone['default_enabled']
    assert_equal false, stone['live_toggle']
    assert_equal 'generated', stone['behavior']

    zombie = by_id.fetch('mob:zombie')
    assert_equal 'mob', zombie['kind']
    assert_equal true, zombie['default_enabled']
    assert_equal false, zombie['live_toggle']
    assert_equal 'generated', zombie['behavior']
  end

  def test_builtin_descriptor_generation_covers_every_entry
    pack = TalonPipeline::Builder.pack_hash(
      registry_source: TalonPipeline::RegistrySource.minimal_fixture,
      protocol: 779,
      release_version: '26.4.1',
      data_version: 5141
    )
    coverage = TalonPipeline::Coverage.evaluate(pack)
    assert_equal true, coverage['complete']
    assert_equal({ 'total' => 7, 'covered' => 7, 'missing_modules' => [] }, coverage['blocks'])
    assert_equal({ 'total' => 2, 'covered' => 2, 'missing_modules' => [] }, coverage['entities'])
    assert_equal({ 'total' => 3, 'covered' => 3, 'missing_modules' => [] }, coverage['mechanics'])
    assert_empty coverage['missing_modules']
  end

  def test_custom_registry_protocol_range_overrides_and_extra_modules
    registry = TalonPipeline::RegistrySource.from_hash(
      {
        'name' => 'custom',
        'protocol_range' => { 'min' => 500, 'max' => 600 },
        'blocks' => { 'custom:ore' => 10, 'custom:stone' => 11 },
        'entities' => { 'custom:golem' => { 'id' => 5, 'health' => 50.0, 'attack_damage' => 4.0, 'movement_speed' => 0.2 } },
        'mechanics' => { 'gravity' => 0.08, 'custom_rule' => 'on' },
        'modules' => {
          'block:ore' => {
            'live_toggle' => true,
            'behavior' => 2,
            'dependencies' => ['mechanic:custom_rule'],
            'conflicts' => ['block:stone'],
            'config_schema' => { 'type' => 'object' }
          },
          'mob:golem' => { 'min_protocol' => 520, 'max_protocol' => 530, 'behavior' => 'implemented' },
          'mechanic:gravity' => { 'live_toggle' => true, 'behavior' => 'partial', 'config_schema' => '{"type":"object"}' },
          'item:emerald' => { 'kind' => 'item', 'display_name' => 'Emerald' }
        }
      },
      fixture: false
    )
    descriptors = TalonPipeline::DescriptorBuilder.build(registry)
    by_id = descriptors.to_h { |descriptor| [descriptor['id'], descriptor] }

    assert_equal %w[block:ore block:stone item:emerald mechanic:custom_rule mechanic:gravity mob:golem],
                 descriptors.map { |d| d['id'] }.sort

    assert_equal 500, by_id['block:stone']['min_protocol']
    assert_equal 600, by_id['block:stone']['max_protocol']
    assert_equal false, by_id['block:stone']['live_toggle']

    ore = by_id['block:ore']
    assert_equal 500, ore['min_protocol']
    assert_equal 600, ore['max_protocol']
    assert_equal true, ore['live_toggle']
    assert_equal 'partial', ore['behavior']
    assert_equal ['mechanic:custom_rule'], ore['dependencies']
    assert_equal ['block:stone'], ore['conflicts']
    assert_equal({ 'type' => 'object' }, ore['config_schema'])

    golem = by_id['mob:golem']
    assert_equal 520, golem['min_protocol']
    assert_equal 530, golem['max_protocol']
    assert_equal 'implemented', golem['behavior']

    gravity = by_id['mechanic:gravity']
    assert_equal true, gravity['live_toggle']
    assert_equal 'partial', gravity['behavior']
    assert_equal({ 'type' => 'object' }, gravity['config_schema'])

    emerald = by_id['item:emerald']
    assert_equal 'item', emerald['kind']
    assert_equal 'Emerald', emerald['display_name']
    assert_equal 500, emerald['min_protocol']
    assert_nil emerald['native_component']

    assert_equal false, registry.to_report['fixture']
  end

  def test_descriptor_builder_rejects_mismatched_kind_prefix
    registry = TalonPipeline::RegistrySource.from_hash(
      {
        'blocks' => { 'minecraft:stone' => 1 },
        'modules' => { 'block:stone' => { 'kind' => 'mob' } }
      }
    )
    error = assert_raises(TalonPipeline::RegistryError) { TalonPipeline::DescriptorBuilder.build(registry) }
    assert_match(/does not match its prefix/, error.message)
  end

  def test_coverage_reports_missing_modules
    pack = {
      'blocks' => { 'minecraft:air' => 0, 'minecraft:stone' => 1 },
      'entities' => { 'minecraft:zombie' => {} },
      'mechanics' => { 'gravity' => '0.08' },
      'modules' => [{ 'id' => 'block:air', 'kind' => 'block' }]
    }
    coverage = TalonPipeline::Coverage.evaluate(pack)
    assert_equal false, coverage['complete']
    assert_equal ['block:stone'], coverage['blocks']['missing_modules']
    assert_equal ['mob:zombie'], coverage['entities']['missing_modules']
    assert_equal ['mechanic:gravity'], coverage['mechanics']['missing_modules']
    assert_equal ['block:stone', 'mechanic:gravity', 'mob:zombie'], coverage['missing_modules']
    error = assert_raises(TalonPipeline::CoverageError) { TalonPipeline::Coverage.validate!(pack) }
    assert_match(/block:stone/, error.message)
  end

  def test_build_all_writes_packs_report_and_checksums_for_unique_protocols
    temp_dir do |dir|
      workspace = build_fake_workspace(dir)
      result = workspace[:build_result]
      report = JSON.parse(File.binread(File.join(workspace[:pack_dir], 'report.json')))

      assert_equal 1, report['schema_version']
      assert_equal [107, 775], report['packs'].map { |entry| entry['protocol'] }
      assert_equal %w[v107.talon v775.talon], report['checksums'].keys.sort
      assert_equal workspace[:sync_result].lock['fingerprint'], report['lock_fingerprint']
      assert_equal true, report.dig('registry', 'fixture')
      assert_match(/NOT full Minecraft registry data/, report.dig('registry', 'description'))

      report['packs'].each do |entry|
        path = File.join(workspace[:pack_dir], entry['file'])
        assert File.file?(path)
        bytes = File.binread(path)
        assert_equal sha256_hex(bytes), entry['sha256']
        assert_equal sha256_hex(bytes), report['checksums'][entry['file']]
        assert_equal bytes.bytesize, entry['size']
        assert_equal true, entry.dig('coverage', 'complete')
        assert_empty entry.dig('coverage', 'missing_modules')
        assert_equal 7, entry['blocks']
        assert_equal 2, entry['entities']
        assert_equal 3, entry['mechanics']
        assert_equal 12, entry['modules']

        pack = TalonPipeline::PackDecoder.decode(bytes)
        assert_equal entry['protocol'], pack['protocol']
        assert_equal entry['release'], pack['release_version']
        assert_equal 5141, pack['data_version']
        assert_equal true, TalonPipeline::Coverage.evaluate(pack)['complete']
      end
      assert_equal '1.9', TalonPipeline::PackDecoder.decode_file(File.join(workspace[:pack_dir], 'v107.talon'))['release_version']
      assert_equal '26.1.2', TalonPipeline::PackDecoder.decode_file(File.join(workspace[:pack_dir], 'v775.talon'))['release_version']
      assert_equal 2, result.packs.length
    end
  end

  def test_build_protocol_filter_and_unknown_protocol_error
    temp_dir do |dir|
      workspace = build_fake_workspace(dir)
      out = File.join(dir, 'only-107')
      builder = TalonPipeline::Builder.new(
        registry_source: workspace[:registry],
        output_dir: out,
        lock_path: workspace[:lock_path],
        cache_dir: workspace[:cache_dir]
      )
      result = builder.build_all(protocols: [107])
      assert_equal ['v107.talon'], Dir.children(out).sort - ['report.json']
      assert_equal [107], result.report['packs'].map { |entry| entry['protocol'] }
      refute File.exist?(File.join(out, 'v775.talon'))

      error = assert_raises(TalonPipeline::UnknownProtocolError) { builder.build_all(protocols: [999]) }
      assert_match(/Protocol 999 is not present in lock/, error.message)
      assert_match(/known protocols: 107, 775/, error.message)
    end
  end

  def test_build_fails_when_descriptor_coverage_is_missing
    temp_dir do |dir|
      workspace = build_fake_workspace(dir)
      out = File.join(dir, 'missing-coverage')
      builder = TalonPipeline::Builder.new(
        registry_source: workspace[:registry],
        output_dir: out,
        lock_path: workspace[:lock_path],
        cache_dir: workspace[:cache_dir],
        descriptor_builder: EmptyDescriptorBuilder
      )
      error = assert_raises(TalonPipeline::CoverageError) { builder.build_all(protocols: [107]) }
      assert_match(/missing module descriptors/, error.message)
      assert_match(/block:air/, error.message)
      refute File.exist?(File.join(out, 'v107.talon'))
      refute File.exist?(File.join(out, 'report.json'))
    end
  end

  def test_build_uses_zero_data_version_when_metadata_and_registry_unknown
    temp_dir do |dir|
      registry = TalonPipeline::RegistrySource.from_hash(
        {
          'name' => 'tiny',
          'blocks' => { 'minecraft:stone' => 1 },
          'entities' => {},
          'mechanics' => {}
        },
        fixture: false
      )
      lock = {
        'protocols' => [{ 'protocol' => 107, 'canonical_release' => '1.9' }],
        'fingerprint' => 'f' * 64
      }
      builder = TalonPipeline::Builder.new(
        registry_source: registry,
        output_dir: File.join(dir, 'out'),
        lock: lock,
        cache_dir: File.join(dir, 'empty-cache')
      )
      result = builder.build_all
      assert_equal 0, result.packs.first['data_version']
      pack = TalonPipeline::PackDecoder.decode_file(File.join(dir, 'out', 'v107.talon'))
      assert_equal 0, pack['data_version']
      assert_equal({ 'minecraft:stone' => 1 }, pack['blocks'])
      assert_equal ['block:stone'], pack['modules'].map { |mod| mod['id'] }
    end
  end

  def test_builds_identical_deterministic_packs_in_separate_directories
    temp_dir do |dir|
      workspace = build_fake_workspace(dir)
      other_out = File.join(dir, 'second-packs')
      other = TalonPipeline::Builder.new(
        registry_source: workspace[:registry],
        output_dir: other_out,
        lock_path: workspace[:lock_path],
        cache_dir: workspace[:cache_dir],
        clock: -> { Time.utc(2026, 12, 31, 12, 0, 0) }
      ).build_all
      workspace[:build_result].packs.each do |entry|
        first = File.binread(File.join(workspace[:pack_dir], entry['file']))
        second = File.binread(File.join(other_out, entry['file']))
        assert_equal first, second
        assert_equal sha256_hex(first), other.checksums.fetch(entry['file'])
      end
      first_report = JSON.parse(File.binread(File.join(workspace[:pack_dir], 'report.json')))
      second_report = JSON.parse(File.binread(File.join(other_out, 'report.json')))
      assert_equal first_report['checksums'], second_report['checksums']
      assert_equal first_report['packs'], second_report['packs']
    end
  end

  def test_explicit_config_schema_hash_key_order_is_canonical_and_deterministic
    first = {
      'protocol' => 1,
      'release_version' => 'x',
      'blocks' => {},
      'entities' => {},
      'mechanics' => {},
      'modules' => [
        {
          'id' => 'mechanic:gravity',
          'kind' => 'mechanic',
          'config_schema' => { 'type' => 'object', 'properties' => { 'b' => { 'type' => 'number' }, 'a' => { 'type' => 'string' } } }
        }
      ]
    }
    second = Marshal.load(Marshal.dump(first))
    second['modules'][0]['config_schema'] = {
      'properties' => { 'a' => { 'type' => 'string' }, 'b' => { 'type' => 'number' } },
      'type' => 'object'
    }
    assert_equal TalonPipeline::PackEncoder.encode(first), TalonPipeline::PackEncoder.encode(second)
  end

  def test_v765_fixture_bytes_match_minecraft_1_20_4_registry_snapshot
    bytes = TalonPipeline::Fixture.v765_bytes
    pack = TalonPipeline::PackDecoder.decode(bytes)

    assert_equal 'TAL3', bytes.byteslice(0, 4)
    assert_equal 3, bytes.byteslice(4, 2).unpack1('n')
    assert_equal 765, pack['protocol']
    assert_equal '1.20.4', pack['release_version']
    assert_equal 3700, pack['data_version']
    assert_equal 15, pack['blocks'].length
    assert_equal({ 'minecraft:stone' => 1, 'minecraft:grass_block' => 9, 'minecraft:oak_leaves' => 264 },
                 pack['blocks'].slice('minecraft:stone', 'minecraft:grass_block', 'minecraft:oak_leaves'))
    assert_equal 120, pack['entities'].fetch('minecraft:zombie')['id']
    assert_equal 6, pack['registries'].length
    assert_equal 145, pack['registries'].sum { |registry| registry['entries'].length }
    dimension_types = pack['registries'].find { |registry| registry['name'] == 'minecraft:dimension_type' }
    assert_equal %w[minecraft:overworld minecraft:overworld_caves minecraft:the_end minecraft:the_nether],
                 dimension_types['entries'].map { |entry| entry['name'] }
    assert_equal 0x0a, dimension_types['entries'].first['nbt'].getbyte(0)

    assert_equal true, TalonPipeline::Coverage.evaluate(pack)['complete']
    assert_equal bytes, TalonPipeline::PackEncoder.encode(pack)

    fixture_path = File.join(TalonPipeline::REPO_ROOT, 'crates', 'talon-data', 'assets', 'v765.talon')
    assert File.file?(fixture_path), "missing generated fixture #{fixture_path}"
    assert_equal bytes, File.binread(fixture_path)
  end

  def test_v779_fixture_bytes_match_offline_fixture_data
    bytes = TalonPipeline::Fixture.v779_bytes
    pack = TalonPipeline::PackDecoder.decode(bytes)

    assert_equal 779, pack['protocol']
    assert_equal '26.4.1', pack['release_version']
    assert_equal 5141, pack['data_version']
    assert_equal(
      {
        'minecraft:air' => 0,
        'minecraft:stone' => 1,
        'minecraft:dirt' => 2,
        'minecraft:grass_block' => 3,
        'minecraft:oak_log' => 4,
        'minecraft:oak_wood' => 5,
        'minecraft:oak_leaves' => 6
      },
      pack['blocks']
    )
    zombie = pack['entities'].fetch('minecraft:zombie')
    assert_equal 70, zombie['id']
    assert_in_delta 20.0, zombie['health'], 1e-6
    assert_in_delta 3.0, zombie['attack_damage'], 1e-6
    assert_in_delta 0.23, zombie['movement_speed'], 1e-6
    player = pack['entities'].fetch('minecraft:player')
    assert_equal(-1, player['id'])
    assert_in_delta 20.0, player['health'], 1e-6
    assert_in_delta 1.0, player['attack_damage'], 1e-6
    assert_in_delta 0.1, player['movement_speed'], 1e-6
    assert_equal(
      { 'gravity' => '0.08', 'wood_decay' => 'true', 'zombie_ai' => 'pathfind_direct' },
      pack['mechanics']
    )

    modules = pack['modules'].to_h { |descriptor| [descriptor['id'], descriptor] }
    assert_equal(
      %w[
        block:air block:dirt block:grass_block block:oak_leaves block:oak_log block:oak_wood block:stone
        mechanic:gravity mechanic:wood_decay mechanic:zombie_ai
        mob:player mob:zombie
      ],
      modules.keys.sort
    )
    stone = modules.fetch('block:stone')
    assert_equal 'block', stone['kind']
    assert_equal true, stone['default_enabled']
    assert_equal false, stone['live_toggle']
    assert_equal 'generated', stone['behavior']

    mob = modules.fetch('mob:zombie')
    assert_equal 'mob', mob['kind']
    assert_equal true, mob['default_enabled']
    assert_equal false, mob['live_toggle']
    assert_equal 'generated', mob['behavior']
    assert_equal 'mob:generic', mob['native_component']

    gravity = modules.fetch('mechanic:gravity')
    assert_equal 'mechanic', gravity['kind']
    assert_equal true, gravity['default_enabled']
    assert_equal true, gravity['live_toggle']
    assert_equal 'partial', gravity['behavior']
    assert_equal 'object', gravity.dig('config_schema', 'type')
    assert_equal 'number', gravity.dig('config_schema', 'properties', 'multiplier', 'type')
    assert_in_delta 0.08, gravity.dig('config_schema', 'properties', 'multiplier', 'default'), 1e-9

    fixture_path = File.join(TalonPipeline::REPO_ROOT, 'crates', 'talon-data', 'assets', 'v779.talon')
    assert File.file?(fixture_path), "missing generated fixture #{fixture_path}"
    assert_equal bytes, File.binread(fixture_path)
  end
end
