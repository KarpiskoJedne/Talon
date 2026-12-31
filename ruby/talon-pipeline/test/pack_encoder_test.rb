# frozen_string_literal: true

require_relative 'test_helper'

class PackEncoderTest < Minitest::Test
  include PipelineTestHelpers

  def minimal_pack
    {
      'protocol' => 765,
      'release_version' => '1.20.4',
      'data_version' => 4189,
      'blocks' => { 'minecraft:stone' => 1 },
      'entities' => {
        'minecraft:zombie' => {
          'id' => 70,
          'health' => 20.0,
          'attack_damage' => 3.0,
          'movement_speed' => 0.23
        }
      },
      'mechanics' => { 'gravity' => 0.08 },
      'modules' => [
        {
          'id' => 'mob:zombie',
          'kind' => 'mob',
          'display_name' => 'Zombie',
          'min_protocol' => 107,
          'max_protocol' => 765,
          'default_enabled' => true,
          'live_toggle' => false,
          'behavior' => 'partial',
          'dependencies' => ['block:stone'],
          'conflicts' => ['mechanic:gravity'],
          'native_component' => 'mob:generic',
          'config_schema' => { 'type' => 'object' }
        }
      ]
    }
  end

  def test_encodes_exact_v2_header_sections_and_module_field_order
    bytes = TalonPipeline::PackEncoder.encode(minimal_pack)
    str = ->(value) { [value.bytesize].pack('n') + value }

    expected = String.new(encoding: Encoding::BINARY)
    expected << 'TAL2'
    expected << [2].pack('n')
    expected << [765].pack('N')
    expected << str.call('1.20.4')
    expected << [4189].pack('N')

    expected << [1].pack('N')
    expected << str.call('minecraft:stone')
    expected << [1].pack('N')

    expected << [1].pack('N')
    expected << str.call('minecraft:zombie')
    expected << [70].pack('l>')
    expected << [20.0].pack('g')
    expected << [3.0].pack('g')
    expected << [0.23].pack('g')

    expected << [1].pack('N')
    expected << str.call('gravity')
    expected << str.call('0.08')

    expected << [1].pack('N')
    expected << str.call('mob:zombie')
    expected << [1].pack('C')
    expected << str.call('Zombie')
    expected << [107].pack('N')
    expected << [765].pack('N')
    expected << [1].pack('C')
    expected << [0].pack('C')
    expected << [2].pack('C')
    expected << [1].pack('n')
    expected << str.call('block:stone')
    expected << [1].pack('n')
    expected << str.call('mechanic:gravity')
    expected << [1].pack('C')
    expected << str.call('mob:generic')
    expected << str.call('{"type":"object"}')

    assert_equal expected.b, bytes
    assert_equal 0, bytes.bytesize - expected.bytesize
  end

  def test_round_trip_decode_preserves_all_fields_and_no_trailing_bytes
    pack = TalonPipeline::PackDecoder.decode(TalonPipeline::PackEncoder.encode(minimal_pack))
    assert_equal 765, pack['protocol']
    assert_equal '1.20.4', pack['release_version']
    assert_equal 4189, pack['data_version']
    assert_equal({ 'minecraft:stone' => 1 }, pack['blocks'])
    assert_in_delta 0.23, pack['entities']['minecraft:zombie']['movement_speed'], 1e-6
    assert_equal({ 'gravity' => '0.08' }, pack['mechanics'])
    mod = pack['modules'].first
    assert_equal 'mob:zombie', mod['id']
    assert_equal 'mob', mod['kind']
    assert_equal 'Zombie', mod['display_name']
    assert_equal 107, mod['min_protocol']
    assert_equal 765, mod['max_protocol']
    assert_equal true, mod['default_enabled']
    assert_equal false, mod['live_toggle']
    assert_equal 'partial', mod['behavior']
    assert_equal ['block:stone'], mod['dependencies']
    assert_equal ['mechanic:gravity'], mod['conflicts']
    assert_equal 'mob:generic', mod['native_component']
    assert_equal({ 'type' => 'object' }, mod['config_schema'])
  end

  def test_module_optional_native_component_and_empty_schema
    pack = minimal_pack
    pack['modules'] = [
      {
        'id' => 'block:stone',
        'kind' => 0,
        'display_name' => 'Stone',
        'behavior' => 0,
        'native_component' => nil,
        'config_schema' => nil
      }
    ]
    bytes = TalonPipeline::PackEncoder.encode(pack)
    decoded = TalonPipeline::PackDecoder.decode(bytes)
    mod = decoded['modules'].first
    assert_equal 'block', mod['kind']
    assert_equal 'generated', mod['behavior']
    assert_nil mod['native_component']
    assert_nil mod['config_schema']
    assert_equal 107, mod['min_protocol']
    assert_equal 0xFFFF_FFFF, mod['max_protocol']
  end

  def test_encoding_is_deterministic_across_hash_and_module_order
    first = minimal_pack
    second = {
      'protocol' => 765,
      'release_version' => '1.20.4',
      'data_version' => 4189,
      'blocks' => { 'minecraft:stone' => 1, 'minecraft:air' => 0 },
      'entities' => {
        'minecraft:player' => { 'id' => -1, 'health' => 20.0, 'attack_damage' => 1.0, 'movement_speed' => 0.1 },
        'minecraft:zombie' => { 'id' => 70, 'health' => 20.0, 'attack_damage' => 3.0, 'movement_speed' => 0.23 }
      },
      'mechanics' => { 'wood_decay' => true, 'gravity' => 0.08 },
      'modules' => [
        { 'id' => 'block:stone', 'kind' => 'block' },
        minimal_pack['modules'].first
      ]
    }
    first['blocks'] = { 'minecraft:air' => 0, 'minecraft:stone' => 1 }
    first['entities'] = second['entities']
    first['mechanics'] = second['mechanics']
    first['modules'] = second['modules'].reverse
    assert_equal TalonPipeline::PackEncoder.encode(first), TalonPipeline::PackEncoder.encode(second)
  end

  def minimal_v3_pack
    nbt = "\x0a\x00\x00".b
    pack = minimal_pack
    pack['registries'] = [
      {
        'name' => 'minecraft:dimension_type',
        'entries' => [
          { 'name' => 'minecraft:overworld', 'nbt_base64' => [nbt].pack('m0') }
        ]
      }
    ]
    pack
  end

  def test_encodes_v3_header_sections_and_registry_section_after_modules
    bytes = TalonPipeline::PackEncoder.encode(minimal_v3_pack)
    str = ->(value) { [value.bytesize].pack('n') + value }

    # A v3 pack is the v2 body with the magic/version changed and a registry
    # section appended after the modules.
    v2_body = TalonPipeline::PackEncoder.encode(minimal_pack)
    expected_prefix = 'TAL3'.b + [3].pack('n') + v2_body.byteslice(6..)
    expected = expected_prefix + [1].pack('N') + str.call('minecraft:dimension_type') +
               [1].pack('N') + str.call('minecraft:overworld') + [3].pack('N') + "\x0a\x00\x00".b
    assert_equal expected, bytes
  end

  def test_v3_round_trip_preserves_registries_and_reencodes_identically
    pack = minimal_v3_pack
    bytes = TalonPipeline::PackEncoder.encode(pack)
    decoded = TalonPipeline::PackDecoder.decode(bytes)
    assert_equal 1, decoded['registries'].length
    registry = decoded['registries'].first
    assert_equal 'minecraft:dimension_type', registry['name']
    entry = registry['entries'].first
    assert_equal 'minecraft:overworld', entry['name']
    assert_equal "\x0a\x00\x00".b, entry['nbt']
    assert_equal bytes, TalonPipeline::PackEncoder.encode(decoded)
  end

  def test_v2_packs_decode_without_registry_section
    decoded = TalonPipeline::PackDecoder.decode(TalonPipeline::PackEncoder.encode(minimal_pack))
    refute decoded.key?('registries')
  end

  def test_v3_encoder_rejects_invalid_registries_and_nbt
    pack = minimal_v3_pack
    pack['registries'][0]['name'] = ''
    error = assert_raises(TalonPipeline::FormatError) { TalonPipeline::PackEncoder.encode(pack) }
    assert_match(/registry name cannot be empty/, error.message)

    pack = minimal_v3_pack
    pack['registries'][0]['entries'] << pack['registries'][0]['entries'].first.dup
    error = assert_raises(TalonPipeline::FormatError) { TalonPipeline::PackEncoder.encode(pack) }
    assert_match(/duplicate entry minecraft:overworld/, error.message)

    pack = minimal_v3_pack
    pack['registries'] << pack['registries'].first.dup
    error = assert_raises(TalonPipeline::FormatError) { TalonPipeline::PackEncoder.encode(pack) }
    assert_match(/duplicate registry entry/, error.message)

    pack = minimal_v3_pack
    pack['registries'][0]['entries'][0]['nbt_base64'] = 'not base64!'
    error = assert_raises(TalonPipeline::FormatError) { TalonPipeline::PackEncoder.encode(pack) }
    assert_match(/invalid base64 NBT/, error.message)

    pack = minimal_v3_pack
    pack['registries'][0]['entries'][0]['nbt_base64'] = [''].pack('m0')
    error = assert_raises(TalonPipeline::FormatError) { TalonPipeline::PackEncoder.encode(pack) }
    assert_match(/NBT is empty/, error.message)

    pack = minimal_v3_pack
    pack['registries'][0]['entries'][0]['nbt_base64'] = ["\x08\x00\x00".b].pack('m0')
    error = assert_raises(TalonPipeline::FormatError) { TalonPipeline::PackEncoder.encode(pack) }
    assert_match(/compound tag/, error.message)

    pack = minimal_v3_pack
    pack['registries'][0]['entries'][0].delete('nbt_base64')
    error = assert_raises(TalonPipeline::FormatError) { TalonPipeline::PackEncoder.encode(pack) }
    assert_match(/missing NBT data/, error.message)
  end

  def test_v3_decoder_rejects_truncated_trailing_and_bad_registry_data
    bytes = TalonPipeline::PackEncoder.encode(minimal_v3_pack)

    error = assert_raises(TalonPipeline::FormatError) { TalonPipeline::PackDecoder.decode(bytes + 'x') }
    assert_match(/trailing bytes after v3 pack/, error.message)

    error = assert_raises(TalonPipeline::FormatError) { TalonPipeline::PackDecoder.decode(bytes[0...-1]) }
    assert_match(/truncated v3 pack/, error.message)

    bad_version = bytes.dup
    bad_version[4, 2] = [2].pack('n')
    error = assert_raises(TalonPipeline::FormatError) { TalonPipeline::PackDecoder.decode(bad_version) }
    assert_match(/unsupported v3 format version/, error.message)

    # Replace the first entry NBT tag byte (last 3 bytes are the NBT payload).
    bad_nbt = bytes.dup
    bad_nbt.setbyte(bad_nbt.bytesize - 3, 0x08)
    error = assert_raises(TalonPipeline::FormatError) { TalonPipeline::PackDecoder.decode(bad_nbt) }
    assert_match(/compound tag/, error.message)
  end

  def test_encoder_rejects_inverted_protocol_range
    pack = minimal_pack
    pack['modules'].first['min_protocol'] = 800
    pack['modules'].first['max_protocol'] = 700
    error = assert_raises(TalonPipeline::FormatError) { TalonPipeline::PackEncoder.encode(pack) }
    assert_match(/inverted protocol range/, error.message)
  end

  def test_encoder_rejects_kind_prefix_mismatch_and_invalid_module_id
    pack = minimal_pack
    pack['modules'].first['kind'] = 'block'
    error = assert_raises(TalonPipeline::FormatError) { TalonPipeline::PackEncoder.encode(pack) }
    assert_match(/kind block but ID prefix says mob/, error.message)

    pack = minimal_pack
    pack['modules'].first['id'] = 'unknown:zombie'
    error = assert_raises(TalonPipeline::FormatError) { TalonPipeline::PackEncoder.encode(pack) }
    assert_match(/invalid module ID/, error.message)
  end

  def test_encoder_rejects_duplicate_modules_and_bad_values
    pack = minimal_pack
    pack['modules'] << pack['modules'].first.dup
    error = assert_raises(TalonPipeline::FormatError) { TalonPipeline::PackEncoder.encode(pack) }
    assert_match(/duplicate module/, error.message)

    pack = minimal_pack
    pack['protocol'] = 0
    assert_raises(TalonPipeline::FormatError) { TalonPipeline::PackEncoder.encode(pack) }

    pack = minimal_pack
    pack['modules'] = [{ 'id' => 'block:stone', 'kind' => 'block', 'behavior' => 'nope' }]
    assert_raises(TalonPipeline::FormatError) { TalonPipeline::PackEncoder.encode(pack) }
  end

  def test_decoder_rejects_trailing_bytes_and_truncated_or_bad_header
    bytes = TalonPipeline::PackEncoder.encode(minimal_pack)

    error = assert_raises(TalonPipeline::FormatError) do
      TalonPipeline::PackDecoder.decode(bytes + 'x')
    end
    assert_match(/trailing bytes/, error.message)

    error = assert_raises(TalonPipeline::FormatError) do
      TalonPipeline::PackDecoder.decode(bytes[0...-1])
    end
    assert_match(/truncated/, error.message)

    bad_version = bytes.dup
    bad_version[4, 2] = [99].pack('n')
    error = assert_raises(TalonPipeline::FormatError) { TalonPipeline::PackDecoder.decode(bad_version) }
    assert_match(/unsupported v2 format version/, error.message)

    bad_magic = bytes.dup
    bad_magic[0, 4] = 'TALN'
    error = assert_raises(TalonPipeline::FormatError) { TalonPipeline::PackDecoder.decode(bad_magic) }
    assert_match(/magic/, error.message)
  end

  def test_decoder_rejects_invalid_boolean_byte
    bytes = TalonPipeline::PackEncoder.encode(minimal_pack)
    # Find default_enabled byte after header, registry, and module name/kind/display/range.
    offset = 4 + 2 + 4
    offset += 2 + '1.20.4'.bytesize + 4
    offset += 4 + 2 + 'minecraft:stone'.bytesize + 4
    offset += 4 + 2 + 'minecraft:zombie'.bytesize + 4 + 4 + 4 + 4
    offset += 4 + 2 + 'gravity'.bytesize + 2 + '0.08'.bytesize
    offset += 4 # module count
    offset += 2 + 'mob:zombie'.bytesize # module id
    offset += 1 + 2 + 'Zombie'.bytesize # kind + display
    offset += 4 + 4 # protocol range
    bytes.setbyte(offset, 2)
    error = assert_raises(TalonPipeline::FormatError) { TalonPipeline::PackDecoder.decode(bytes) }
    assert_match(/invalid boolean/, error.message)
  end
end
