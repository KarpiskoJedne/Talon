# frozen_string_literal: true

require_relative 'test_helper'

class VanillaFilesTest < Minitest::Test
  MANIFEST_PATH = File.expand_path('../../../data/vanilla/26.1.2/vanilla_files.json', __dir__)

  def test_loads_checked_in_26_1_2_manifest_and_validates_every_file
    vanilla = TalonPipeline::VanillaFiles.load(MANIFEST_PATH)
    assert_equal '26.1.2', vanilla.version
    assert_equal 775, vanilla.protocol
    assert_equal 8283, vanilla.files.length
    assert_equal 8283, vanilla.module_ids.length
    assert_includes vanilla.module_ids, 'vanilla:minecraft/advancement/adventure/root.json'
    assert_includes vanilla.module_ids, 'vanilla:.mcassetsroot'
  end

  def test_module_ids_are_unique_and_cover_files
    vanilla = TalonPipeline::VanillaFiles.load(MANIFEST_PATH)
    ids = vanilla.module_ids
    assert_equal ids.uniq.length, ids.length
    assert_equal ids.length, vanilla.files.length
  end

  def test_module_overrides_disable_a_file
    vanilla = TalonPipeline::VanillaFiles.load(
      MANIFEST_PATH,
      module_overrides: { 'vanilla:minecraft/advancement/adventure/root.json' => false }
    )
    assert_equal 8282, vanilla.files.length
    refute_includes vanilla.module_ids, 'vanilla:minecraft/advancement/adventure/root.json'
  end

  def test_module_overrides_enable_a_file
    vanilla = TalonPipeline::VanillaFiles.load(
      MANIFEST_PATH,
      module_overrides: { 'vanilla:minecraft/advancement/adventure/root.json' => true }
    )
    assert_equal 8283, vanilla.files.length
    assert_includes vanilla.module_ids, 'vanilla:minecraft/advancement/adventure/root.json'
  end

  def test_unknown_module_override_raises
    error = assert_raises(TalonPipeline::ManifestError) do
      TalonPipeline::VanillaFiles.load(
        MANIFEST_PATH,
        module_overrides: { 'vanilla:does/not/exist.json' => false }
      )
    end
    assert_match(/unknown module vanilla:does\/not\/exist\.json/, error.message)
  end

  def test_invalid_override_value_raises
    error = assert_raises(TalonPipeline::ManifestError) do
      TalonPipeline::VanillaFiles.load(
        MANIFEST_PATH,
        module_overrides: { 'vanilla:.mcassetsroot' => 'yes' }
      )
    end
    assert_match(/must be true or false/, error.message)
  end

  def test_missing_manifest_raises
    error = assert_raises(TalonPipeline::ManifestError) do
      TalonPipeline::VanillaFiles.load('/nonexistent/vanilla_files.json')
    end
    assert_match(/not found/, error.message)
  end

  def test_missing_file_raises
    dir = Dir.mktmpdir('talon-vanilla-files-test')
    manifest = {
      'version' => '1.9',
      'protocol' => 107,
      'files' => [{ 'path' => 'missing.json', 'size' => 0, 'sha256' => Digest::SHA256.hexdigest('') }]
    }
    path = File.join(dir, 'vanilla_files.json')
    File.write(path, JSON.generate(manifest))
    error = assert_raises(TalonPipeline::ManifestError) { TalonPipeline::VanillaFiles.load(path) }
    assert_match(/missing on disk: missing.json/, error.message)
  end

  def test_sha_mismatch_raises
    dir = Dir.mktmpdir('talon-vanilla-files-test')
    File.write(File.join(dir, 'a.txt'), 'x')
    manifest = {
      'version' => '1.9',
      'protocol' => 107,
      'files' => [{ 'path' => 'a.txt', 'size' => 1, 'sha256' => Digest::SHA256.hexdigest('y') }]
    }
    path = File.join(dir, 'vanilla_files.json')
    File.write(path, JSON.generate(manifest))
    error = assert_raises(TalonPipeline::ManifestError) { TalonPipeline::VanillaFiles.load(path) }
    assert_match(/sha256 mismatch for a.txt/, error.message)
  end

  def test_invalid_file_entry_raises
    dir = Dir.mktmpdir('talon-vanilla-files-test')
    manifest = {
      'version' => '1.9',
      'protocol' => 107,
      'files' => [{ 'path' => 'a.txt', 'size' => -1, 'sha256' => 'not-a-sha' }]
    }
    path = File.join(dir, 'vanilla_files.json')
    File.write(path, JSON.generate(manifest))
    error = assert_raises(TalonPipeline::ManifestError) { TalonPipeline::VanillaFiles.load(path) }
    assert_match(/size must be a non-negative integer/, error.message)
  end
end
