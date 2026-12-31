# frozen_string_literal: true

module TalonPipeline
  class Error < StandardError; end

  class UsageError < Error; end
  class ManifestError < Error; end
  class LockError < Error; end
  class IntegrityError < Error; end
  class FetchError < Error; end
  class ProtocolError < Error; end
  class UnknownProtocolError < ProtocolError; end
  class RegistryError < Error; end
  class CoverageError < Error; end
  class FormatError < Error; end
end
