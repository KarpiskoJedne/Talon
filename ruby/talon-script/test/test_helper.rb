# frozen_string_literal: true

require 'minitest/autorun'
require 'fileutils'
require 'json'
require 'socket'
require 'stringio'
require 'tmpdir'
require_relative '../lib/talon_script'

# A tiny one-connection Unix socket server driven by a request handler.
# The handler receives the parsed JSON request and the connected socket.
class ScriptedServer
  attr_reader :path, :requests

  def initialize(&handler)
    @dir = Dir.mktmpdir('talon-script-test')
    @path = File.join(@dir, 'control.sock')
    @server = UNIXServer.new(@path)
    @requests = []
    @handler = handler
    @socket = nil
    @thread = Thread.new { serve }
  end

  def close
    @server.close unless @server.closed?
  rescue IOError
    nil
  ensure
    begin
      @socket&.close unless @socket&.closed?
    rescue IOError
      nil
    end
    @thread.join(2)
    FileUtils.remove_entry(@dir) if @dir && Dir.exist?(@dir)
  end

  private

  def serve
    @socket = @server.accept
    while (line = @socket.gets)
      request = JSON.parse(line)
      @requests << request
      @handler.call(request, @socket)
    end
  rescue IOError, Errno::EPIPE, Errno::ECONNRESET, JSON::ParserError
    nil
  ensure
    begin
      @socket&.close unless @socket&.closed?
    rescue IOError
      nil
    end
  end
end

module ScriptTestHelpers
  def write_json_line(socket, object)
    socket.write("#{JSON.generate(object)}\n")
    socket.flush
  end
end
