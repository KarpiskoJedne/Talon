# frozen_string_literal: true

require 'json'
require 'time'
require 'rubygems/version'

module TalonPipeline
  CheckResult = Struct.new(:errors, :packs_checked, :protocols, keyword_init: true) do
    def success?
      errors.empty?
    end
  end

  # Offline validation of lock consistency, pack presence, canonical hashes,
  # coverage, and unknown protocol gaps.
  class Checker
    REQUIRED_SOURCE_KEYS = %w[manifest historical_releases pinned_protocol_map].freeze

    def initialize(lock_path: DEFAULT_LOCK_PATH, packs_dir: DEFAULT_PACKS_DIR,
                   historical_path: DEFAULT_HISTORICAL_PATH)
      @lock_path = File.expand_path(lock_path)
      @packs_dir = File.expand_path(packs_dir)
      @historical_path = historical_path
    end

    def run
      errors = []
      packs_checked = 0
      lock = begin
        Lock.load(@lock_path)
      rescue LockError => e
        return CheckResult.new(errors: [e.message], packs_checked: 0, protocols: [])
      end

      validate_lock(lock, errors)
      protocols = lock['unique_protocols'].is_a?(Array) ? lock['unique_protocols'].grep(Integer) : []
      canonical_releases = canonical_release_map(lock)
      report = load_report(errors)
      report_packs = validate_report_structure(report, lock, errors)

      validate_packs(lock, protocols, canonical_releases, report, report_packs, errors)
      packs_checked = protocols.length
      CheckResult.new(errors: errors, packs_checked: packs_checked, protocols: protocols)
    end

    private

    def validate_lock(lock, errors)
      if lock['schema_version'] != Lock::SCHEMA_VERSION
        errors << "lock schema_version must be #{Lock::SCHEMA_VERSION}, got #{lock['schema_version'].inspect}"
      end
      errors << 'lock is missing generated_at' unless lock['generated_at'].is_a?(String)
      errors << 'lock is missing releases array' unless lock['releases'].is_a?(Array)

      releases = lock['releases'].is_a?(Array) ? lock['releases'] : []
      errors << 'lock releases array is empty' if releases.empty?

      versions = {}
      releases.each_with_index do |release, index|
        unless release.is_a?(Hash)
          errors << "lock release at index #{index} is not an object"
          next
        end

        version = release['version']
        if !version.is_a?(String) || version.empty?
          errors << "lock release at index #{index} has no version"
        elsif versions.key?(version)
          errors << "lock contains duplicate release #{version}"
        else
          versions[version] = release
          begin
            if Gem::Version.new(version) < Gem::Version.new(MIN_VERSION)
              errors << "lock release #{version} is older than minimum supported #{MIN_VERSION}"
            end
          rescue ArgumentError
            errors << "lock release #{version} is not a valid Gem::Version"
          end
        end

        protocol = release['protocol']
        unless protocol.is_a?(Integer) && protocol.positive? && protocol <= 0xFFFF_FFFF
          errors << "lock release #{version} has an unknown/invalid protocol #{protocol.inspect}"
        end
        unless release['metadata_url'].is_a?(String) && !release['metadata_url'].empty?
          errors << "lock release #{version} is missing metadata_url"
        end
        unless release['metadata_sha1'].is_a?(String) && /\A[0-9a-f]{40}\z/i.match?(release['metadata_sha1'])
          errors << "lock release #{version} has an invalid metadata_sha1"
        end
        unless release['canonical'] == true || release['canonical'] == false
          errors << "lock release #{version} must have a boolean canonical flag"
        end
        unless release['aliases'].is_a?(Array) && release['aliases'].all? { |item| item.is_a?(String) }
          errors << "lock release #{version} must have a string aliases array"
        end
      end

      validate_latest(lock, releases, versions, errors)
      validate_protocol_groups(lock, releases, versions, errors)
      validate_fingerprint(lock, errors)
      validate_sources(lock, errors)
      validate_historical_protocols(releases, errors)
    rescue StandardError => e
      errors << "lock validation crashed: #{e.class}: #{e.message}"
    end

    def validate_latest(lock, releases, versions, errors)
      latest_release = lock['latest_release']
      unless latest_release.is_a?(String) && versions.key?(latest_release)
        errors << "lock latest_release #{latest_release.inspect} is not one of the releases"
        return
      end

      expected_protocol = versions.fetch(latest_release)['protocol']
      if lock['latest_protocol'] != expected_protocol
        errors << "lock latest_protocol #{lock['latest_protocol'].inspect} does not match " \
                  "#{latest_release} protocol #{expected_protocol.inspect}"
      end

      newest = sort_releases(releases).first
      if newest && newest['version'] != latest_release
        errors << "lock latest_release #{latest_release} is not the newest release #{newest['version']}"
      end
    end

    def validate_protocol_groups(lock, releases, _versions, errors)
      grouped = releases.select { |release| release.is_a?(Hash) && release['protocol'].is_a?(Integer) }
                        .group_by { |release| release['protocol'] }
      expected_protocols = grouped.keys.sort

      unique_protocols = lock['unique_protocols']
      unless unique_protocols.is_a?(Array) && unique_protocols.all? { |item| item.is_a?(Integer) }
        errors << 'lock unique_protocols must be an integer array'
      else
        if unique_protocols != unique_protocols.uniq.sort
          errors << 'lock unique_protocols must be unique and sorted ascending'
        end
        if unique_protocols != expected_protocols
          missing = expected_protocols - unique_protocols
          extra = unique_protocols - expected_protocols
          errors << "lock unique_protocols disagrees with releases (missing #{missing.inspect}, extra #{extra.inspect})"
        end
      end

      expected_canonical = {}
      grouped.each do |protocol, group|
        ordered = sort_releases(group)
        canonical = ordered.first['version']
        expected_canonical[protocol] = canonical
        canonical_entries = group.select { |release| release['canonical'] == true }
        if canonical_entries.length != 1
          errors << "protocol #{protocol} must have exactly one canonical release, found #{canonical_entries.length}"
        elsif canonical_entries.first['version'] != canonical
          errors << "protocol #{protocol} canonical release should be #{canonical}, " \
                    "not #{canonical_entries.first['version']}"
        end

        group_versions = group.map { |release| release['version'] }.sort
        group.each do |release|
          aliases = release['aliases']
          next unless aliases.is_a?(Array)

          expected_aliases = group_versions - [release['version']]
          if aliases.map(&:to_s).sort != expected_aliases.sort
            errors << "lock release #{release['version']} aliases #{aliases.inspect} do not match " \
                      "protocol #{protocol} sibling releases #{expected_aliases.inspect}"
          end
        end
      end

      groups = lock['protocols']
      unless groups.is_a?(Array)
        errors << 'lock protocols must be an array of protocol groups'
        return
      end

      group_protocols = []
      groups.each do |group|
        unless group.is_a?(Hash)
          errors << 'lock protocol group entry is not an object'
          next
        end
        protocol = group['protocol']
        unless protocol.is_a?(Integer)
          errors << "lock protocol group has invalid protocol #{protocol.inspect}"
          next
        end
        group_protocols << protocol
        if group_protocols.count(protocol) > 1
          errors << "lock protocols contains duplicate protocol #{protocol}"
          next
        end
        unless grouped.key?(protocol)
          errors << "lock protocol group #{protocol} has no releases"
          next
        end

        expected = expected_canonical.fetch(protocol)
        if group['canonical_release'] != expected
          errors << "lock protocol group #{protocol} canonical_release should be #{expected}, " \
                    "got #{group['canonical_release'].inspect}"
        end

        expected_releases = grouped.fetch(protocol).map { |release| release['version'] }.sort
        actual_releases = group['releases']
        unless actual_releases.is_a?(Array) && actual_releases.map(&:to_s).sort == expected_releases
          errors << "lock protocol group #{protocol} releases are inconsistent"
        end
        expected_aliases = expected_releases - [expected]
        actual_aliases = group['aliases']
        unless actual_aliases.is_a?(Array) && actual_aliases.map(&:to_s).sort == expected_aliases.sort
          errors << "lock protocol group #{protocol} aliases are inconsistent"
        end
      end

      unless group_protocols.sort == expected_protocols
        errors << "lock protocols groups do not match release protocols"
      end
    end

    def validate_fingerprint(lock, errors)
      fingerprint = lock['fingerprint']
      unless fingerprint.is_a?(String) && /\A[0-9a-f]{64}\z/.match?(fingerprint)
        errors << 'lock is missing a valid SHA256 fingerprint'
        return
      end

      expected = Lock.fingerprint(lock)
      errors << "lock fingerprint mismatch (expected #{expected}, got #{fingerprint})" if expected != fingerprint
    end

    def validate_sources(lock, errors)
      sources = lock['sources']
      unless sources.is_a?(Hash)
        errors << 'lock is missing sources provenance'
        return
      end

      REQUIRED_SOURCE_KEYS.each do |key|
        errors << "lock sources is missing #{key}" unless sources[key].is_a?(Hash)
      end
      manifest = sources['manifest']
      if manifest.is_a?(Hash) && manifest['url'].to_s.empty?
        errors << 'lock sources.manifest is missing url'
      end
    end

    def validate_historical_protocols(releases, errors)
      return unless File.file?(@historical_path)

      data = JSON.parse(File.binread(@historical_path))
      return unless data.is_a?(Hash) && data['releases'].is_a?(Array)

      historical = data['releases'].each_with_object({}) do |entry, map|
        next unless entry.is_a?(Hash) && entry['version'] && entry['protocol']

        map[entry['version'].to_s] = entry['protocol']
      end
      releases.each do |release|
        next unless release.is_a?(Hash)

        version = release['version'].to_s
        protocol = release['protocol']
        if historical.key?(version) && historical[version] != protocol
          errors << "lock protocol for #{version} (#{protocol.inspect}) disagrees with historical map " \
                    "(#{historical[version]})"
        end
      end
    rescue JSON::ParserError => e
      errors << "could not parse historical protocol map: #{e.message}"
    end

    def load_report(errors)
      path = File.join(@packs_dir, 'report.json')
      unless File.file?(path)
        errors << "missing build report: #{path}"
        return nil
      end

      parsed = JSON.parse(File.binread(path))
      unless parsed.is_a?(Hash)
        errors << "build report #{path} is not a JSON object"
        return nil
      end
      parsed
    rescue JSON::ParserError => e
      errors << "could not parse build report #{path}: #{e.message}"
      nil
    end

    def validate_report_structure(report, lock, errors)
      return {} unless report

      if report['schema_version'] != 1
        errors << "report schema_version must be 1, got #{report['schema_version'].inspect}"
      end
      if report.key?('lock_fingerprint') && report['lock_fingerprint'] != lock['fingerprint']
        errors << 'report lock_fingerprint does not match lock fingerprint'
      end

      packs = report['packs']
      unless packs.is_a?(Array)
        errors << 'report is missing packs array'
        return {}
      end
      report_by_protocol = {}
      packs.each do |entry|
        unless entry.is_a?(Hash) && entry['protocol'].is_a?(Integer)
          errors << 'report contains a malformed pack entry'
          next
        end
        protocol = entry['protocol']
        if report_by_protocol.key?(protocol)
          errors << "report contains duplicate pack entry for protocol #{protocol}"
        else
          report_by_protocol[protocol] = entry
        end
      end

      lock_protocols = lock['unique_protocols'].is_a?(Array) ? lock['unique_protocols'].grep(Integer) : []
      extra = report_by_protocol.keys - lock_protocols
      unless extra.empty?
        errors << "report describes protocols not present in lock: #{extra.sort.join(', ')}"
      end

      checksums = report['checksums']
      unless checksums.is_a?(Hash)
        errors << 'report is missing checksums object'
      end
      report_by_protocol
    end

    def validate_packs(lock, protocols, canonical_releases, report, report_packs, errors)
      lock_protocols = protocols
      expected_files = lock_protocols.map { |protocol| "v#{protocol}.talon" }
      if report && report['checksums'].is_a?(Hash)
        extra_checksums = report['checksums'].keys - expected_files
        unless extra_checksums.empty?
          errors << "report checksums contains unknown files: #{extra_checksums.sort.join(', ')}"
        end
      end

      if Dir.exist?(@packs_dir)
        Dir.children(@packs_dir).grep(/\Av(\d+)\.talon\z/).each do |filename|
          protocol = filename[/\Av(\d+)\.talon\z/, 1].to_i
          next if lock_protocols.include?(protocol)

          errors << "unexpected pack file #{filename} for protocol #{protocol} not present in lock (unknown protocol gap)"
        end
      else
        errors << "packs directory not found: #{@packs_dir}"
      end

      lock_protocols.each do |protocol|
        filename = "v#{protocol}.talon"
        path = File.join(@packs_dir, filename)
        unless File.file?(path)
          errors << "missing pack file #{path} for protocol #{protocol}"
          next
        end

        report_entry = report_packs[protocol]
        unless report && report_entry
          errors << "report has no entry for pack #{filename}"
        end

        bytes = File.binread(path)
        sha256 = TalonPipeline.sha256_bytes(bytes)
        validate_report_entry(report, report_entry, filename, bytes, sha256, errors) if report_entry

        decoded = begin
          PackDecoder.decode(bytes)
        rescue FormatError => e
          errors << "pack #{filename} is invalid: #{e.message}"
          next
        end

        if decoded['protocol'] != protocol
          errors << "pack #{filename} header protocol #{decoded['protocol']} does not match lock protocol #{protocol}"
        end
        expected_release = canonical_releases[protocol]
        if expected_release && decoded['release_version'] != expected_release
          errors << "pack #{filename} release #{decoded['release_version'].inspect} does not match " \
                    "canonical release #{expected_release.inspect}"
        end

        validate_deterministic_encoding(decoded, bytes, filename, errors)
        validate_coverage(decoded, report_entry, filename, errors)
        validate_report_counts(decoded, report_entry, filename, errors) if report_entry
      end
    end

    def validate_report_entry(report, entry, filename, bytes, sha256, errors)
      if entry['file'] != filename
        errors << "report entry for protocol #{entry['protocol']} has file #{entry['file'].inspect}, expected #{filename}"
      end
      if entry['sha256'] != sha256
        errors << "report sha256 mismatch for #{filename}: expected #{entry['sha256'].inspect}, got #{sha256}"
      end
      if entry['size'] != bytes.bytesize
        errors << "report size mismatch for #{filename}: expected #{entry['size'].inspect}, got #{bytes.bytesize}"
      end
      checksums = report['checksums']
      if checksums.is_a?(Hash) && checksums[filename] != sha256
        errors << "report checksums entry mismatch for #{filename}"
      end
    end

    def validate_deterministic_encoding(decoded, bytes, filename, errors)
      reencoded = PackEncoder.encode(decoded)
      if reencoded != bytes
        errors << "pack #{filename} is not in canonical deterministic encoding (re-encoded bytes differ)"
      end
    rescue Error => e
      errors << "pack #{filename} could not be re-encoded deterministically: #{e.message}"
    end

    def validate_coverage(decoded, report_entry, filename, errors)
      coverage = Coverage.evaluate(decoded)
      unless coverage['complete']
        errors << "pack #{filename} is missing module descriptors for: #{coverage['missing_modules'].join(', ')}"
      end
      return unless report_entry

      reported = report_entry['coverage']
      unless reported.is_a?(Hash)
        errors << "report entry for #{filename} is missing coverage data"
        return
      end
      unless reported['complete'] == coverage['complete']
        errors << "report coverage completeness for #{filename} does not match pack"
      end
      if reported['missing_modules'].is_a?(Array) && reported['missing_modules'] != coverage['missing_modules']
        errors << "report coverage missing_modules for #{filename} does not match pack"
      end
    end

    def validate_report_counts(decoded, report_entry, filename, errors)
      expected = {
        'blocks' => decoded['blocks'].length,
        'entities' => decoded['entities'].length,
        'mechanics' => decoded['mechanics'].length,
        'modules' => decoded['modules'].length
      }
      expected.each do |field, value|
        next if report_entry[field] == value

        errors << "report #{field} count mismatch for #{filename}: expected #{report_entry[field].inspect}, got #{value}"
      end
      if report_entry['release'] && report_entry['release'] != decoded['release_version']
        errors << "report release for #{filename} does not match pack release"
      end
      if report_entry['protocol'] != decoded['protocol']
        errors << "report protocol for #{filename} does not match pack protocol"
      end
    end

    def canonical_release_map(lock)
      if lock['protocols'].is_a?(Array)
        lock['protocols'].each_with_object({}) do |group, map|
          next unless group.is_a?(Hash) && group['protocol'].is_a?(Integer)

          map[group['protocol']] = group['canonical_release']
        end
      else
        {}
      end
    end

    def sort_releases(releases)
      releases.sort do |a, b|
        time_cmp = compare_times(b['release_time'], a['release_time'])
        next time_cmp unless time_cmp.zero?

        version_cmp = compare_versions(b['version'], a['version'])
        next version_cmp unless version_cmp.zero?

        b['version'].to_s <=> a['version'].to_s
      end
    end

    def compare_times(left, right)
      parse_time(left) <=> parse_time(right)
    end

    def parse_time(value)
      return Time.at(0).utc if value.nil? || value.to_s.empty?

      Time.iso8601(value.to_s).utc
    rescue ArgumentError
      Time.at(0).utc
    end

    def compare_versions(left, right)
      Gem::Version.new(left.to_s) <=> Gem::Version.new(right.to_s)
    rescue ArgumentError
      left.to_s <=> right.to_s
    end
  end
end
