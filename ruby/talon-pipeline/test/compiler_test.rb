# frozen_string_literal: true

require_relative 'test_helper'
require_relative '../compiler'

class StubAssetPipeline < TalonAssetPipeline
  def initialize(manifest:, version_metadata:, **options)
    super(**options)
    @manifest = manifest
    @version_metadata = version_metadata
  end

  def fetch_version_manifest
    @manifest
  end

  def fetch_json(_url)
    @version_metadata
  end
end

class TalonAssetPipelineTest < Minitest::Test
  include PipelineTestHelpers

  VERSION_URL = 'https://example.test/version.json'
  MANIFEST = {
    'latest' => { 'release' => '1.21.4' },
    'versions' => [
      { 'id' => '1.21.4', 'url' => VERSION_URL }
    ]
  }.freeze

  def test_compile_writes_v2_protocol_specific_binary_store
    temp_dir do |dir|
      pipeline = build_pipeline(dir, manifest: MANIFEST, version_metadata: { 'protocol_version' => 769 })

      path = nil
      capture_io { path = pipeline.compile! }

      assert_equal File.join(dir, 'out', 'v769.talon'), path
      assert File.file?(path)

      pack = TalonPipeline::PackDecoder.decode_file(path)
      assert_equal 769, pack['protocol']
      assert_equal '1.21.4', pack['release_version']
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

      assert_equal(
        {
          'gravity' => '0.08',
          'wood_decay' => 'true',
          'zombie_ai' => 'pathfind_direct'
        },
        pack['mechanics']
      )
      assert_equal 12, pack['modules'].length
      assert_equal true, TalonPipeline::Coverage.evaluate(pack)['complete']
    end
  end

  def test_compile_resolves_protocol_from_historical_map_without_metadata_protocol
    temp_dir do |dir|
      pipeline = build_pipeline(dir, manifest: MANIFEST, version_metadata: {})

      path = nil
      capture_io { path = pipeline.compile! }

      assert_equal File.join(dir, 'out', 'v769.talon'), path
      pack = TalonPipeline::PackDecoder.decode_file(path)
      assert_equal 769, pack['protocol']
    end
  end

  def test_compile_does_not_fall_back_to_protocol_765_for_unknown_release
    temp_dir do |dir|
      manifest = {
        'latest' => { 'release' => '99.0.0' },
        'versions' => [{ 'id' => '99.0.0', 'url' => VERSION_URL }]
      }
      pipeline = build_pipeline(dir, manifest: manifest, version_metadata: {})

      error = assert_raises(TalonPipeline::UnknownProtocolError) { capture_io { pipeline.compile! } }
      assert_match(/Refusing to guess/, error.message)
      assert_match(/99\.0\.0/, error.message)
      refute File.exist?(File.join(dir, 'out', 'v765.talon'))
      assert_empty Dir.children(File.join(dir, 'out'))
    end
  end

  def test_compile_rejects_manifest_without_matching_release
    temp_dir do |dir|
      manifest = {
        'latest' => { 'release' => '1.21.4' },
        'versions' => [{ 'id' => '1.20.6', 'url' => VERSION_URL }]
      }
      pipeline = build_pipeline(dir, manifest: manifest, version_metadata: {})

      error = assert_raises(TalonPipeline::ManifestError) { capture_io { pipeline.compile! } }
      assert_match(/Could not find latest release 1\.21\.4/, error.message)
      assert_empty Dir.children(File.join(dir, 'out'))
    end
  end

  def test_compile_rejects_manifest_without_latest_release
    temp_dir do |dir|
      pipeline = build_pipeline(dir, manifest: { 'versions' => [] }, version_metadata: {})

      error = assert_raises(TalonPipeline::ManifestError) { capture_io { pipeline.compile! } }
      assert_match(/Could not determine latest release/, error.message)
    end
  end

  def test_legacy_encode_method_emits_v2_pack
    temp_dir do |dir|
      pipeline = build_pipeline(dir, manifest: MANIFEST, version_metadata: {})
      bytes = pipeline.encode(
        {
          'protocol' => 765,
          'version' => '1.20.4',
          'blocks' => { 'minecraft:stone' => 1 },
          'entities' => { 'minecraft:zombie' => { 'id' => 70, 'health' => 20.0 } },
          'mechanics' => { 'gravity' => 0.08 }
        }
      )
      pack = TalonPipeline::PackDecoder.decode(bytes)
      assert_equal 765, pack['protocol']
      assert_equal '1.20.4', pack['release_version']
      assert_equal 'TAL2', bytes[0, 4]
      assert_equal %w[block:stone mechanic:gravity mob:zombie], pack['modules'].map { |m| m['id'] }
    end
  end

  private

  def build_pipeline(dir, manifest:, version_metadata:)
    StubAssetPipeline.new(
      manifest: manifest,
      version_metadata: version_metadata,
      assets_dir: File.join(dir, 'assets'),
      output_dir: File.join(dir, 'out')
    )
  end
end
