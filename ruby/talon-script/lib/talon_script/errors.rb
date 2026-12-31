# frozen_string_literal: true

module TalonScript
  class Error < StandardError; end
  class UsageError < Error; end
  class ConfigError < Error; end
  class ConnectionError < Error; end
  class ConnectionClosed < ConnectionError; end
  class TimeoutError < Error; end
  class ProtocolError < Error; end
  class RemoteError < Error; end
end
