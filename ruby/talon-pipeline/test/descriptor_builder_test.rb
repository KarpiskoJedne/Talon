# frozen_string_literal: true

require_relative 'test_helper'

class DescriptorBuilderTest < Minitest::Test
  def test_default_descriptors_enable_every_module
    registry = TalonPipeline::RegistrySource.minimal_fixture
    descriptors = TalonPipeline::DescriptorBuilder.build(registry)
    gravity = descriptors.find { |descriptor| descriptor['id'] == 'mechanic:gravity' }
    refute_nil gravity
    assert gravity['default_enabled']
  end

  def test_module_overrides_disable_a_module
    registry = TalonPipeline::RegistrySource.minimal_fixture
    descriptors = TalonPipeline::DescriptorBuilder.build(
      registry,
      module_overrides: { 'mechanic:gravity' => false }
    )
    gravity = descriptors.find { |descriptor| descriptor['id'] == 'mechanic:gravity' }
    refute_nil gravity
    refute gravity['default_enabled']
  end

  def test_unknown_module_override_raises
    registry = TalonPipeline::RegistrySource.minimal_fixture
    error = assert_raises(TalonPipeline::RegistryError) do
      TalonPipeline::DescriptorBuilder.build(
        registry,
        module_overrides: { 'mechanic:nonexistent' => false }
      )
    end
    assert_match(/unknown module mechanic:nonexistent/, error.message)
  end

  def test_invalid_override_value_raises
    registry = TalonPipeline::RegistrySource.minimal_fixture
    error = assert_raises(TalonPipeline::RegistryError) do
      TalonPipeline::DescriptorBuilder.build(
        registry,
        module_overrides: { 'mechanic:gravity' => 'yes' }
      )
    end
    assert_match(/must be true or false/, error.message)
  end

  def test_registry_source_normalizes_module_overrides
    data = JSON.parse(File.read(TalonPipeline::DEFAULT_FIXTURE_PATH))
    data['module_overrides'] = { 'mechanic:gravity' => false, 'block:stone' => true }
    registry = TalonPipeline::RegistrySource.from_hash(data)
    assert_equal({ 'mechanic:gravity' => false, 'block:stone' => true }, registry.module_overrides)
  end
end
