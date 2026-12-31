#!/usr/bin/env ruby
# frozen_string_literal: true

require_relative '../lib/talon_pipeline'

root = TalonPipeline::REPO_ROOT
output = File.join(root, 'crates', 'talon-data', 'assets', 'v765.talon')
pack = TalonPipeline::Fixture.v765_pack
TalonPipeline::Coverage.validate!(pack, label: 'v765 fixture')
bytes = TalonPipeline::PackEncoder.encode(pack)
TalonPipeline.atomic_write(output, bytes)
puts "Generated #{output} (#{bytes.bytesize} bytes, sha256 #{TalonPipeline.sha256_bytes(bytes)})"
