# frozen_string_literal: true

require_relative 'test_helper'

class TalonScriptConfigTest < Minitest::Test
  def test_parses_full_config_and_normalizes_subscriptions
    config = TalonScript::Config.parse(JSON.generate(
      'client' => 'ops',
      'live' => true,
      'modules' => [
        { 'id' => 'mechanic:gravity', 'enabled' => true, 'config' => { 'multiplier' => 0.04 } },
        { 'id' => 'mob:zombie', 'enabled' => false }
      ],
      'subscribe' => %w[player_join player_join module_changed]
    ))

    assert_equal 'ops', config.client_name
    assert config.live
    assert_equal 2, config.modules.length
    assert_equal({ 'id' => 'mechanic:gravity', 'enabled' => true, 'config' => { 'multiplier' => 0.04 } }, config.modules[0])
    assert_equal %w[player_join module_changed], config.subscribe
  end

  def test_overrides_merge_in_order_and_create_missing_entries
    config = TalonScript::Config.from_hash(
      'modules' => [{ 'id' => 'mob:zombie', 'enabled' => true }],
      'subscribe' => ['player_join']
    )
    merged = config.with_overrides(['mob:zombie=off', 'mechanic:gravity=on'])

    assert_equal({ 'id' => 'mob:zombie', 'enabled' => false }, merged.modules[0])
    assert_equal({ 'id' => 'mechanic:gravity', 'enabled' => true }, merged.modules[1])
    assert_equal ['player_join'], merged.subscribe
    assert config.modules[0]['enabled'], 'original config is not mutated'
  end

  def test_with_live_returns_updated_config
    config = TalonScript::Config.from_hash('modules' => [{ 'id' => 'mechanic:gravity', 'enabled' => true }])
    refute config.live
    assert config.with_live(true).live
    refute config.with_live(false).live
  end

  def test_rejects_unknown_keys_invalid_ids_and_invalid_types
    cases = [
      ['{"unknown":true}', TalonScript::ConfigError],
      ['{"modules":[{"id":"nope","enabled":true}]}', TalonScript::ConfigError],
      ['{"modules":[{"id":"mob:zombie","enabled":"yes"}]}', TalonScript::ConfigError],
      ['{"modules":[{"id":"mob:zombie","enabled":true,"extra":1}]}', TalonScript::ConfigError],
      ['{"modules":[{"id":"mob:zombie","enabled":true,"config":[]}]}', TalonScript::ConfigError],
      ['{"subscribe":[1]}', TalonScript::ConfigError],
      ['{"live":"yes"}', TalonScript::ConfigError],
      ['[]', TalonScript::ConfigError],
      ['{not json}', TalonScript::ConfigError]
    ]

    cases.each do |raw, error_class|
      assert_raises(error_class, "expected rejection for #{raw}") do
        TalonScript::Config.parse(raw)
      end
    end
  end

  def test_rejects_invalid_override_syntax
    config = TalonScript::Config.new
    assert_raises(TalonScript::ConfigError) { config.with_overrides(['mob:zombie']) }
    assert_raises(TalonScript::ConfigError) { config.with_overrides(['mob:zombie=maybe']) }
  end
end
