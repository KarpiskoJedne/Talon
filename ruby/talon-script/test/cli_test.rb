# frozen_string_literal: true

require_relative 'test_helper'

class FakeControlClient
  attr_reader :calls, :closed

  def initialize
    @calls = []
    @closed = false
  end

  def hello(client:)
    @calls << [:hello, client]
    { 'protocol' => 1, 'type' => 'hello_ack', 'server_version' => '0.1.0', 'enabled' => [], 'auto_enabled' => [] }
  end

  def apply(modules:, live: false, request_id: nil)
    @calls << [:apply, modules, live, request_id]
    { 'protocol' => 1, 'type' => 'apply_result', 'request_id' => request_id || 'generated', 'ok' => true, 'changed' => [], 'enabled' => [], 'error' => nil }
  end

  def subscribe(events:)
    @calls << [:subscribe, events]
    { 'protocol' => 1, 'type' => 'subscribe_ack', 'events' => events }
  end

  def read_event(timeout: nil)
    @calls << [:read_event, timeout]
    { 'protocol' => 1, 'type' => 'event', 'name' => 'player_join', 'data' => { 'player' => 'Steve' } }
  end

  def close
    @closed = true
  end
end

class TalonScriptCliTest < Minitest::Test
  def run_cli(argv, client: FakeControlClient.new)
    stdout = StringIO.new
    stderr = StringIO.new
    cli = TalonScript::CLI.new(
      stdout: stdout,
      stderr: stderr,
      env: { 'TALON_CONTROL_SOCKET' => '/tmp/talon-test.sock' },
      client_factory: ->(_socket, _timeout) { client }
    )
    status = cli.run(argv)
    [status, stdout.string, stderr.string, client]
  end

  def test_help_and_version_do_not_connect
    status, stdout, _stderr, client = run_cli(['--help'])
    assert_equal 0, status
    assert_includes stdout, 'Usage: talon-script'
    assert_empty client.calls

    status, stdout, _stderr, = run_cli(['--version'])
    assert_equal 0, status
    assert_equal "#{TalonScript::VERSION}\n", stdout
  end

  def test_hello_emits_json
    status, stdout, stderr, client = run_cli(['hello', '--client', 'ops'])
    assert_equal 0, status
    assert_equal '', stderr
    assert_equal({ 'protocol' => 1, 'type' => 'hello_ack', 'server_version' => '0.1.0', 'enabled' => [], 'auto_enabled' => [] }, JSON.parse(stdout))
    assert_equal [:hello, 'ops'], client.calls.first
    assert client.closed
  end

  def test_apply_uses_overrides_and_exits_nonzero_on_failure
    status, stdout, _stderr, client = run_cli(['apply', '--set', 'mob:zombie=off', '--live', '--request-id', 'r1'])
    assert_equal 0, status
    assert_equal 'r1', JSON.parse(stdout)['request_id']
    assert_equal [:apply, [{ 'id' => 'mob:zombie', 'enabled' => false }], true, 'r1'], client.calls.first

    failing = FakeControlClient.new
    failing.define_singleton_method(:apply) do |modules:, live: false, request_id: nil|
      @calls << [:apply, modules, live, request_id]
      { 'protocol' => 1, 'type' => 'apply_result', 'request_id' => request_id, 'ok' => false, 'changed' => [], 'enabled' => [], 'error' => 'nope' }
    end
    status, stdout, _stderr, = run_cli(['apply', '--set', 'mob:zombie=off'], client: failing)
    assert_equal 1, status
    assert_equal false, JSON.parse(stdout)['ok']
  end

  def test_watch_subscribes_and_stops_after_count
    status, stdout, _stderr, client = run_cli(['watch', '--event', 'player_join', '--count', '1'])
    assert_equal 0, status
    lines = stdout.lines.map { |line| JSON.parse(line) }
    assert_equal %w[subscribe_ack event], lines.map { |line| line['type'] }
    assert_equal [:subscribe, ['player_join']], client.calls[0]
    assert_equal [:read_event, nil], client.calls[1]
  end

  def test_usage_errors_exit_two_and_close_client
    status, _stdout, stderr, client = run_cli(['apply'])
    assert_equal 2, status
    assert_includes stderr, 'apply requires at least one module'
    assert client.closed

    status, _stdout, stderr, = run_cli(['wat'])
    assert_equal 2, status
    assert_includes stderr, 'unknown command'
  end

  def test_run_executes_config_action_file
    Dir.mktmpdir('talon-script-cli') do |dir|
      path = File.join(dir, 'action.json')
      File.write(path, JSON.generate(
        'client' => 'ops',
        'modules' => [{ 'id' => 'mechanic:gravity', 'enabled' => true, 'config' => { 'multiplier' => 0.05 } }],
        'subscribe' => ['player_join']
      ))

      status, stdout, _stderr, client = run_cli(['run', '--config', path, '--count', '1'])
      assert_equal 0, status
      lines = stdout.lines.map { |line| JSON.parse(line) }
      assert_equal %w[hello_ack apply_result subscribe_ack event], lines.map { |line| line['type'] }
      assert_equal [:hello, 'ops'], client.calls[0]
      assert_equal false, client.calls[1][2]
    end
  end
end
