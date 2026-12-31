# frozen_string_literal: true

require_relative 'test_helper'

class TalonScriptClientTest < Minitest::Test
  include ScriptTestHelpers

  def test_hello_apply_and_subscribe_roundtrip
    server = ScriptedServer.new do |request, socket|
      case request['type']
      when 'hello'
        write_json_line(socket, {
          'protocol' => 1, 'type' => 'hello_ack', 'server_version' => '0.1.0',
          'enabled' => ['mechanic:gravity'], 'auto_enabled' => []
        })
      when 'apply'
        write_json_line(socket, {
          'protocol' => 1, 'type' => 'apply_result', 'request_id' => request['request_id'],
          'ok' => true, 'changed' => ['mob:zombie'], 'enabled' => ['mechanic:gravity'], 'error' => nil
        })
      when 'subscribe'
        # Deliver an event before the ack to verify client-side queuing.
        write_json_line(socket, {
          'protocol' => 1, 'type' => 'event', 'name' => 'player_join', 'data' => { 'player' => 'Steve' }
        })
        write_json_line(socket, {
          'protocol' => 1, 'type' => 'subscribe_ack', 'events' => request['events']
        })
      end
    end
    begin
      client = TalonScript::Client.new(socket_path: server.path, timeout: 2).connect!
      hello = client.hello(client: 'tests')
      assert_equal ['mechanic:gravity'], hello['enabled']

      applied = client.apply(
        modules: [{ 'id' => 'mob:zombie', 'enabled' => false }],
        live: false,
        request_id: 'req-test'
      )
      assert applied['ok']
      assert_equal 'req-test', server.requests[1]['request_id']
      assert_equal false, server.requests[1]['live']

      ack = client.subscribe(events: ['player_join'])
      assert_equal ['player_join'], ack['events']
      event = client.read_event(timeout: 1)
      assert_equal 'player_join', event['name']
      assert_equal 'Steve', event['data']['player']
      client.close
      refute client.connected?
    ensure
      server.close
    end
  end

  def test_protocol_mismatch_is_reported
    server = ScriptedServer.new do |_request, socket|
      write_json_line(socket, {
        'protocol' => 1, 'type' => 'apply_result', 'request_id' => 'wrong',
        'ok' => true, 'changed' => [], 'enabled' => [], 'error' => nil
      })
    end
    begin
      client = TalonScript::Client.new(socket_path: server.path, timeout: 2).connect!
      assert_raises(TalonScript::ProtocolError) do
        client.apply(modules: [{ 'id' => 'mob:zombie', 'enabled' => false }], request_id: 'expected')
      end
    ensure
      server.close
    end
  end

  def test_remote_error_raises
    server = ScriptedServer.new do |_request, socket|
      write_json_line(socket, { 'protocol' => 1, 'type' => 'error', 'error' => 'boom' })
    end
    begin
      client = TalonScript::Client.new(socket_path: server.path, timeout: 2).connect!
      error = assert_raises(TalonScript::RemoteError) { client.hello }
      assert_equal 'boom', error.message
    ensure
      server.close
    end
  end

  def test_timeout_and_unreachable_socket_are_reported
    server = ScriptedServer.new { |_request, _socket| nil }
    begin
      client = TalonScript::Client.new(socket_path: server.path, timeout: 0.05).connect!
      assert_raises(TalonScript::TimeoutError) { client.hello }
    ensure
      server.close
    end

    assert_raises(TalonScript::ConnectionError) do
      TalonScript::Client.new(socket_path: '/nonexistent/talon-control.sock', timeout: 0.1).connect!
    end
  end
end
