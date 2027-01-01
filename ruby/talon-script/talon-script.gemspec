# frozen_string_literal: true

require_relative 'lib/talon_script/version'

Gem::Specification.new do |spec|
  spec.name = 'talon-script'
  spec.version = TalonScript::VERSION
  spec.authors = ['Talon contributors']
  spec.email = ['maintainers@talon.invalid']

  spec.summary = 'Ruby control-plane sidecar client for Talon'
  spec.description = 'Declarative sidecar and CLI for the Talon control protocol v1 over a Unix socket.'
  spec.homepage = 'https://github.com/KarpiskoJedne/Talon'
  spec.license = 'LicenseRef-Talon-Source-Available-1.0'
  spec.required_ruby_version = '>= 3.2'

  spec.metadata = {
    'source_code_uri' => 'https://github.com/KarpiskoJedne/Talon',
    'rubygems_mfa_required' => 'true'
  }

  spec.files = Dir['lib/**/*.rb', 'exe/*', 'README.md']
  spec.bindir = 'exe'
  spec.executables = ['talon-script']
  spec.require_paths = ['lib']

  spec.add_dependency 'json', '>= 2.7', '< 4.0'
end
