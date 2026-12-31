# frozen_string_literal: true

module TalonPipeline
  # Repository version file lives at <repo>/VERSION, four directories above
  # lib/talon_pipeline/version.rb.
  VERSION_FILE = File.expand_path('../../../../VERSION', __dir__)
  VERSION = File.file?(VERSION_FILE) ? File.read(VERSION_FILE).strip : '0.1.0'
end
