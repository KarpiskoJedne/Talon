# frozen_string_literal: true

require 'json'
require 'securerandom'
require 'socket'

module TalonScript
  # Newline-delimited JSON client for the Talon control protocol v1.
  #
  # The client is intentionally synchronous: one request is outstanding at a
  # time, server-pushed events are queued while waiting for a response, and
  # event disconnects never alter the game's last accepted module state.
  class Client
    DEFAULT_TIMEOUT = 5.0
    MAX_LINE_BYTES = 1 << 20

    attr_reader :socket_path, :timeout, :protocol

    def initialize(socket_path:, timeout: DEFAULT_TIMEOUT, protocol: CONTROL_PROTOCOL_VERSION)
      raise ArgumentError, 'socket_path must not be empty' if socket_path.to_s.empty?
      raise ArgumentError, 'timeout must be positive' unless timeout.nil? || timeout.to_f.positive?

      @socket_path = socket_path.to_s
      @timeout = timeout
      @protocol = protocol
      @socket = nil
      @buffer = +''
      @pending_events = []
    end

    def connect!
      @socket = UNIXSocket.new(@socket_path)
      @buffer = +''
      self
    rescue SystemCallError, SocketError => e
      raise ConnectionError, "could not connect to control socket #{@socket_path}: #{e.message}"
    end

    def connected?
      !@socket.nil? && !@socket.closed?
    end

    def close
      @socket&.close unless @socket&.closed?
    rescue SystemCallError
      nil
    ensure
      @socket = nil
      @buffer = +''
      @pending_events.clear
    end

    def hello(client: 'talon-script')
      send_message('protocol' => @protocol, 'type' => 'hello', 'client' => client.to_s)
      response = await_response('hello_ack')
      validate_hello!(response)
      response
    end

    def apply(modules:, live: false, request_id: nil)
      request_id = request_id.to_s
      request_id = "req-#{Process.pid}-#{SecureRandom.hex(6)}" if request_id.empty?
      payload = {
        'protocol' => @protocol,
        'type' => 'apply',
        'request_id' => request_id,
        'live' => live ? true : false,
        'modules' => normalize_modules(modules)
      }
      send_message(payload)
      response = await_response('apply_result')
      validate_apply_result!(response, request_id)
      response
    end

    def subscribe(events:)
      normalized = normalize_events(events)
      send_message('protocol' => @protocol, 'type' => 'subscribe', 'events' => normalized)
      response = await_response('subscribe_ack')
      unless response['events'].is_a?(Array) && response['events'].all? { |event| event.is_a?(String) }
        raise ProtocolError, 'subscribe_ack has an invalid events list'
      end
      response
    end

    # Returns the next queued or newly received event. When `timeout` is nil the
    # call blocks until an event arrives or the connection closes.
    def read_event(timeout: nil)
      return @pending_events.shift unless @pending_events.empty?

      loop do
        message = read_message(timeout)
        case message['type']
        when 'event'
          validate_event!(message)
          return message
        when 'error'
          raise RemoteError, message['error'].to_s
        else
          raise ProtocolError, "expected an event but received #{message['type'].inspect}"
        end
      end
    end

    private

    def send_message(message)
      raise ConnectionError, 'control socket is not connected' unless connected?

      line = JSON.generate(message) << "\n"
      @socket.write(line)
    rescue SystemCallError, IOError => e
      raise ConnectionError, "failed to write control message: #{e.message}"
    end

    def await_response(expected_type)
      loop do
        message = read_message(@timeout)
        case message['type']
        when expected_type
          return message
        when 'event'
          validate_event!(message)
          @pending_events << message
        when 'error'
          raise RemoteError, message['error'].to_s
        else
          raise ProtocolError, "expected #{expected_type} but received #{message['type'].inspect}"
        end
      end
    end

    def read_message(timeout)
      line = read_line(timeout)
      message = begin
        JSON.parse(line)
      rescue JSON::ParserError => e
        raise ProtocolError, "server sent malformed JSON: #{e.message}"
      end
      raise ProtocolError, 'server message must be a JSON object' unless message.is_a?(Hash)

      version = message['protocol']
      unless version == @protocol
        raise ProtocolError, "unsupported control protocol version #{version.inspect} (expected #{@protocol})"
      end
      unless message['type'].is_a?(String) && !message['type'].empty?
        raise ProtocolError, 'server message is missing a type'
      end

      message
    end

    def read_line(timeout)
      deadline = timeout.nil? ? nil : monotonic + timeout.to_f
      loop do
        newline = @buffer.index("\n")
        if newline
          line = @buffer.slice!(0, newline + 1)
          raise ProtocolError, 'server message exceeds maximum line length' if line.bytesize > MAX_LINE_BYTES

          return line.chomp("\n").chomp("\r")
        end
        raise ProtocolError, 'server message exceeds maximum line length' if @buffer.bytesize > MAX_LINE_BYTES

        remaining = deadline.nil? ? nil : deadline - monotonic
        if remaining && remaining <= 0
          raise TimeoutError, "timed out after #{timeout}s waiting for the control server"
        end

        ready = IO.select([@socket], nil, nil, remaining)
        if ready.nil?
          raise TimeoutError, "timed out after #{timeout}s waiting for the control server"
        end

        chunk = @socket.read_nonblock(4096, exception: false)
        case chunk
        when :wait_readable
          next
        when nil
          raise ConnectionClosed, 'control server closed the connection'
        else
          @buffer << chunk
        end
      end
    rescue SystemCallError, IOError => e
      raise ConnectionError, "failed to read from control socket: #{e.message}"
    end

    def normalize_modules(modules)
      raise ArgumentError, 'modules must be an Array' unless modules.is_a?(Array)

      modules.map do |entry|
        raise ArgumentError, 'each module request must be an object' unless entry.is_a?(Hash)

        normalized = string_keys(entry)
        id = normalized['id']
        raise ArgumentError, 'module request requires a string id' unless id.is_a?(String) && !id.empty?

        enabled = normalized['enabled']
        unless enabled == true || enabled == false
          raise ArgumentError, "module #{id} requires a boolean enabled value"
        end

        request = { 'id' => id, 'enabled' => enabled }
        if normalized.key?('config')
          config = normalized['config']
          raise ArgumentError, "module #{id} config must be an object" unless config.is_a?(Hash)

          request['config'] = config
        end
        request
      end
    end

    def normalize_events(events)
      raise ArgumentError, 'events must be an Array' unless events.is_a?(Array)

      events.map do |event|
        raise ArgumentError, 'event names must be non-empty strings' unless event.is_a?(String) && !event.empty?

        event
      end
    end

    def validate_hello!(response)
      unless response['server_version'].is_a?(String)
        raise ProtocolError, 'hello_ack is missing server_version'
      end
      %w[enabled auto_enabled].each do |field|
        value = response[field]
        unless value.is_a?(Array) && value.all? { |item| item.is_a?(String) }
          raise ProtocolError, "hello_ack has an invalid #{field} list"
        end
      end
    end

    def validate_apply_result!(response, request_id)
      unless response['request_id'] == request_id
        raise ProtocolError, 'apply_result request_id does not match the request'
      end
      unless response['ok'] == true || response['ok'] == false
        raise ProtocolError, 'apply_result is missing a boolean ok field'
      end
      %w[changed enabled].each do |field|
        value = response[field]
        unless value.is_a?(Array) && value.all? { |item| item.is_a?(String) }
          raise ProtocolError, "apply_result has an invalid #{field} list"
        end
      end
      return if response['error'].nil? || response['error'].is_a?(String)

      raise ProtocolError, 'apply_result has an invalid error field'
    end

    def validate_event!(message)
      unless message['name'].is_a?(String) && !message['name'].empty?
        raise ProtocolError, 'event is missing a name'
      end
      raise ProtocolError, 'event is missing a data field' unless message.key?('data')
    end

    def string_keys(hash)
      hash.each_with_object({}) { |(key, value), result| result[key.to_s] = value }
    end

    def monotonic
      Process.clock_gettime(Process::CLOCK_MONOTONIC)
    end
  end
end
