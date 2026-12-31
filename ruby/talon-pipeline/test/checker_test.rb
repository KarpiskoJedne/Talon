# frozen_string_literal: true

require_relative 'test_helper'
require 'stringio'

class CheckerTest < Minitest::Test
  include PipelineTestHelpers

  def run_checker(workspace)
    TalonPipeline::Checker.new(
      lock_path: workspace[:lock_path],
      packs_dir: workspace[:pack_dir]
    ).run
  end

  def update_report_for_pack(workspace, protocol, bytes)
    report_path = File.join(workspace[:pack_dir], 'report.json')
    report = JSON.parse(File.binread(report_path))
    entry = report['packs'].find { |pack| pack['protocol'] == protocol }
    digest = sha256_hex(bytes)
    entry['sha256'] = digest
    entry['size'] = bytes.bytesize
    report['checksums'][entry['file']] = digest
    File.write(report_path, JSON.pretty_generate(report))
    report
  end

  def test_valid_workspace_passes_check
    temp_dir do |dir|
      workspace = build_fake_workspace(dir)
      result = run_checker(workspace)
      assert result.success?, result.errors.join("\n")
      assert_equal 2, result.packs_checked
      assert_equal [107, 775], result.protocols
    end
  end

  def test_check_fails_on_missing_pack_file
    temp_dir do |dir|
      workspace = build_fake_workspace(dir)
      File.delete(File.join(workspace[:pack_dir], 'v107.talon'))
      result = run_checker(workspace)
      refute result.success?
      assert result.errors.any? { |error| error.include?('missing pack file') && error.include?('v107.talon') },
             result.errors.inspect
    end
  end

  def test_check_fails_on_uncovered_module_even_with_updated_hashes
    temp_dir do |dir|
      workspace = build_fake_workspace(dir)
      path = File.join(workspace[:pack_dir], 'v107.talon')
      pack = TalonPipeline::PackDecoder.decode_file(path)
      pack['modules'].reject! { |mod| mod['id'] == 'block:stone' }
      bytes = TalonPipeline::PackEncoder.encode(pack)
      File.binwrite(path, bytes)
      report = update_report_for_pack(workspace, 107, bytes)
      report_entry = report['packs'].find { |entry| entry['protocol'] == 107 }
      report_entry['modules'] = pack['modules'].length
      File.write(File.join(workspace[:pack_dir], 'report.json'), JSON.pretty_generate(report))

      result = run_checker(workspace)
      refute result.success?
      assert result.errors.any? { |error| error.include?('missing module descriptors for: block:stone') },
             result.errors.inspect
    end
  end

  def test_check_fails_on_hash_mismatch_and_corrupt_pack
    temp_dir do |dir|
      workspace = build_fake_workspace(dir)
      path = File.join(workspace[:pack_dir], 'v775.talon')
      File.binwrite(path, File.binread(path) + 'x')
      result = run_checker(workspace)
      refute result.success?
      assert result.errors.any? { |error| error.include?('sha256 mismatch') }, result.errors.inspect
      assert result.errors.any? { |error| error.include?('trailing bytes') || error.include?('invalid') },
             result.errors.inspect
    end
  end

  def test_check_fails_on_extra_pack_for_unknown_protocol_gap
    temp_dir do |dir|
      workspace = build_fake_workspace(dir)
      FileUtils.cp(File.join(workspace[:pack_dir], 'v107.talon'), File.join(workspace[:pack_dir], 'v999.talon'))
      result = run_checker(workspace)
      refute result.success?
      assert result.errors.any? { |error| error.include?('unexpected pack file v999.talon') && error.include?('unknown protocol gap') },
             result.errors.inspect
    end
  end

  def test_check_fails_on_missing_report
    temp_dir do |dir|
      workspace = build_fake_workspace(dir)
      File.delete(File.join(workspace[:pack_dir], 'report.json'))
      result = run_checker(workspace)
      refute result.success?
      assert result.errors.any? { |error| error.include?('missing build report') }, result.errors.inspect
    end
  end

  def test_check_fails_on_fingerprint_mismatch
    temp_dir do |dir|
      workspace = build_fake_workspace(dir)
      lock = JSON.parse(File.binread(workspace[:lock_path]))
      lock['fingerprint'] = '0' * 64
      File.write(workspace[:lock_path], JSON.pretty_generate(lock))

      result = run_checker(workspace)
      refute result.success?
      assert result.errors.any? { |error| error.include?('fingerprint mismatch') }, result.errors.inspect
    end
  end

  def test_check_fails_on_unique_protocols_inconsistency
    temp_dir do |dir|
      workspace = build_fake_workspace(dir)
      lock = JSON.parse(File.binread(workspace[:lock_path]))
      lock['unique_protocols'] = [107]
      lock['fingerprint'] = TalonPipeline::Lock.fingerprint(lock)
      File.write(workspace[:lock_path], JSON.pretty_generate(lock))

      result = run_checker(workspace)
      refute result.success?
      assert result.errors.any? { |error| error.include?('unique_protocols disagrees with releases') },
             result.errors.inspect
    end
  end

  def test_check_fails_on_wrong_canonical_release
    temp_dir do |dir|
      workspace = build_fake_workspace(dir)
      lock = JSON.parse(File.binread(workspace[:lock_path]))
      releases = lock['releases']
      releases.each { |release| release['canonical'] = release['protocol'] == 775 ? release['version'] == '26.1.1' : release['canonical'] }
      lock['protocols'].each do |group|
        group['canonical_release'] = '26.1.1' if group['protocol'] == 775
      end
      lock['fingerprint'] = TalonPipeline::Lock.fingerprint(lock)
      File.write(workspace[:lock_path], JSON.pretty_generate(lock))

      result = run_checker(workspace)
      refute result.success?
      assert result.errors.any? { |error| error.include?('canonical release should be 26.1.2') },
             result.errors.inspect
    end
  end

  def test_check_fails_when_lock_protocol_disagrees_with_historical_map
    temp_dir do |dir|
      workspace = build_fake_workspace(dir)
      lock = JSON.parse(File.binread(workspace[:lock_path]))
      release = lock['releases'].find { |entry| entry['version'] == '1.9' }
      release['protocol'] = 108
      lock['unique_protocols'] = [108, 775]
      lock['protocols'].find { |group| group['protocol'] == 107 }['protocol'] = 108
      lock['fingerprint'] = TalonPipeline::Lock.fingerprint(lock)
      File.write(workspace[:lock_path], JSON.pretty_generate(lock))

      result = run_checker(workspace)
      refute result.success?
      assert result.errors.any? { |error| error.include?('disagrees with historical map') }, result.errors.inspect
      assert result.errors.any? { |error| error.include?('missing pack file') && error.include?('v108.talon') },
             result.errors.inspect
    end
  end

  def test_check_fails_on_noncanonical_pack_encoding
    temp_dir do |dir|
      workspace = build_fake_workspace(dir)
      path = File.join(workspace[:pack_dir], 'v107.talon')
      bytes = File.binread(path)
      noncanonical = reverse_block_entries(bytes)
      refute_equal bytes, noncanonical
      File.binwrite(path, noncanonical)
      update_report_for_pack(workspace, 107, noncanonical)

      result = run_checker(workspace)
      refute result.success?
      assert result.errors.any? { |error| error.include?('canonical deterministic encoding') }, result.errors.inspect
    end
  end

  private

  def reverse_block_entries(bytes)
    io = StringIO.new(bytes)
    io.read(4) # magic
    io.read(2) # version
    io.read(4) # protocol
    release_len = io.read(2).unpack1('n')
    io.read(release_len)
    io.read(4) # data_version
    count_offset = io.pos
    count = io.read(4).unpack1('N')
    entries = count.times.map do
      start = io.pos
      length = io.read(2).unpack1('n')
      io.read(length + 4)
      bytes[start...io.pos]
    end
    rest = bytes[io.pos..]
    bytes[0...count_offset] + [count].pack('N') + entries.reverse.join + rest
  end
end
