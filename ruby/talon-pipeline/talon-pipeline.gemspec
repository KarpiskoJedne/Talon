# frozen_string_literal: true

require_relative 'lib/talon_pipeline/version'

Gem::Specification.new do |spec|
  spec.name = 'talon-pipeline'
  spec.version = TalonPipeline::VERSION
  spec.authors = ['Talon contributors']
  spec.email = ['maintainers@talon.invalid']

  spec.summary = 'Offline-capable Minecraft asset and module-pack pipeline for Talon'
  spec.description = 'Synchronizes Minecraft release metadata with pinned protocol provenance, ' \
                     'builds deterministic v2 .talon data packs with module descriptors, and validates them offline.'
  spec.homepage = 'https://github.com/KarpiskoJedne/Talon'
  spec.license = 'LicenseRef-Talon-Source-Available-1.0'
  spec.required_ruby_version = '>= 3.2'

  spec.metadata = {
    'source_code_uri' => 'https://github.com/KarpiskoJedne/Talon',
    'rubygems_mfa_required' => 'true'
  }

  spec.files = Dir[
    'lib/**/*.rb',
    'exe/*',
    'fixtures/*.json',
    'script/*.rb',
    'compiler.rb',
    'README.md'
  ]
  spec.bindir = 'exe'
  spec.executables = ['talon-pipeline']
  spec.require_paths = ['lib']

  spec.add_dependency 'fileutils', '~> 1.7'
  spec.add_dependency 'json', '>= 2.7', '< 4.0'
  spec.add_dependency 'net-http', '~> 0.4'
end
