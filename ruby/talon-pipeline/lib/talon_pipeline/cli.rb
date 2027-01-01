# frozen_string_literal: true

require 'json'
require 'optparse'

module TalonPipeline
  class CLI
    def initialize(fetcher: nil, stdout: $stdout, stderr: $stderr,
                   clock: -> { Time.now.utc }, sleeper: nil,
                   historical_path: nil, protocol_map_url: nil, protocol_map_sha256: nil)
      @fetcher = fetcher || HttpFetcher.new
      @stdout = stdout
      @stderr = stderr
      @clock = clock
      @sleeper = sleeper || ->(seconds) { sleep(seconds) }
      @historical_path = historical_path || DEFAULT_HISTORICAL_PATH
      @protocol_map_url = protocol_map_url || ProtocolResolver::PINNED_PROTOCOL_MAP_URL
      @protocol_map_sha256 = protocol_map_sha256 || ProtocolResolver::PINNED_PROTOCOL_MAP_SHA256
    end

    def run(argv)
      args = argv.dup
      if args.empty? || %w[-h --help help].include?(args.first)
        @stdout.puts help_text
        return 0
      end
      if %w[-v --version version].include?(args.first)
        @stdout.puts VERSION
        return 0
      end

      command = args.shift
      case command
      when 'sync' then run_sync(args)
      when 'build' then run_build(args)
      when 'check' then run_check(args)
      when 'compile' then run_compile(args)
      when 'vanilla' then run_vanilla(args)
      else
        raise UsageError, "unknown command #{command.inspect}\n\n#{help_text}"
      end
    rescue OptionParser::ParseError => e
      @stderr.puts "error: #{e.message}"
      1
    rescue Error => e
      @stderr.puts "error: #{e.message}"
      1
    rescue StandardError => e
      @stderr.puts "error: #{e.class}: #{e.message}"
      1
    end

    private

    def help_text
      <<~HELP
        Usage: talon-pipeline <command> [options]

        Commands:
          sync     Fetch fresh Mojang manifest, resolve protocols, cache metadata, write lock
          build    Build v2 .talon packs per unique protocol from offline registry data
          check    Offline validation of lock, packs, deterministic hashes, and coverage
          compile  Legacy-like single compile of the latest release
          vanilla  Validate the checked-in vanilla file manifest
          version  Print version
          help     Show this help

        Only stable release channel versions >= 1.9 are supported; snapshots are rejected.
        Run `talon-pipeline <command> --help` for command-specific options.
      HELP
    end

    def run_vanilla(args)
      options = { manifest: DEFAULT_VANILLA_MANIFEST_PATH }
      overrides = {}
      help = false
      parser = OptionParser.new do |opts|
        opts.banner = 'Usage: talon-pipeline vanilla [options]'
        opts.on('--manifest PATH', 'Vanilla files manifest path') do |value|
          options[:manifest] = File.expand_path(value)
        end
        opts.on('--module-overrides KEY=VALUE',
                'Disable/enable a vanilla file module (KEY=true or KEY=false)') do |value|
          key, separator, enabled = value.partition('=')
          unless separator == '=' && ['true', 'false'].include?(enabled)
            raise OptionParser::InvalidArgument, 'expected KEY=true or KEY=false'
          end
          overrides[key] = (enabled == 'true')
        end
        opts.on('-h', '--help', 'Show vanilla help') { help = true }
      end
      parser.parse!(args)
      if help
        @stdout.puts parser
        return 0
      end
      raise UsageError, "unexpected arguments: #{args.join(' ')}" unless args.empty?
      vanilla = TalonPipeline::VanillaFiles.load(options[:manifest], module_overrides: overrides)
      @stdout.puts JSON.generate({
        version: vanilla.version,
        protocol: vanilla.protocol,
        files: vanilla.files.length,
        modules: vanilla.module_ids.length
      })
      0
    end

    def run_sync(args)
      options = {
        cache: DEFAULT_CACHE_DIR,
        lock: DEFAULT_LOCK_PATH,
        offline: false,
        download_artifacts: false,
        snapshots: false,
        workers: 4
      }
      help = false
      parser = OptionParser.new do |opts|
        opts.banner = 'Usage: talon-pipeline sync [options]'
        opts.on('--cache DIR', 'Cache directory (default: .cache/talon under repo root)') do |value|
          options[:cache] = File.expand_path(value)
        end
        opts.on('--lock PATH', 'Lock output path (default: data/versions.lock.json)') do |value|
          options[:lock] = File.expand_path(value)
        end
        opts.on('--download-artifacts', 'Also download client/server jars (large)') do
          options[:download_artifacts] = true
        end
        opts.on('--offline', 'Build the lock from the curated historical releases without any network access') do
          options[:offline] = true
        end
        opts.on('--snapshots', 'Unsupported: snapshots are not available') do
          options[:snapshots] = true
        end
        opts.on('--historical PATH', 'Historical protocol map path') do |value|
          options[:historical] = File.expand_path(value)
        end
        opts.on('--workers N', Integer, 'Metadata download worker threads (default: 4)') do |value|
          options[:workers] = value
        end
        opts.on('-h', '--help', 'Show sync help') { help = true }
      end
      parser.parse!(args)
      if help
        @stdout.puts parser
        return 0
      end
      raise UsageError, "unexpected arguments: #{args.join(' ')}" unless args.empty?
      if options[:snapshots]
        raise UsageError, 'Snapshots are not supported; Talon syncs only the stable release channel.'
      end

      downloader = Downloader.new(
        cache_dir: options[:cache],
        fetcher: @fetcher,
        sleeper: @sleeper,
        workers: options[:workers]
      )
      sync = VersionSync.new(
        downloader: downloader,
        lock_path: options[:lock],
        historical_path: options[:historical] || @historical_path,
        protocol_map_url: @protocol_map_url,
        protocol_map_sha256: @protocol_map_sha256,
        workers: options[:workers],
        clock: @clock
      )
      result = sync.sync(offline: options[:offline], download_artifacts: options[:download_artifacts])
      lock = result.lock
      @stdout.puts "[sync] wrote #{result.lock_path}"
      @stdout.puts "[sync] latest release: #{lock['latest_release']} (protocol #{lock['latest_protocol']})"
      @stdout.puts "[sync] releases: #{lock['releases'].length} across #{lock['unique_protocols'].length} unique protocols"
      @stdout.puts "[sync] new releases: #{result.new_releases.empty? ? 'none' : result.new_releases.join(', ')}"
      unless result.removed_releases.empty?
        @stdout.puts "[sync] removed releases: #{result.removed_releases.join(', ')}"
      end
      @stdout.puts "[sync] metadata: #{result.downloaded_metadata_count} downloaded, " \
                   "#{result.cached_metadata_count} cached"
      if options[:download_artifacts]
        @stdout.puts "[sync] artifacts: #{result.downloaded_artifact_count} downloaded, " \
                     "#{result.artifact_results.length - result.downloaded_artifact_count} cached"
      end
      0
    end

    def run_build(args)
      options = {
        lock: DEFAULT_LOCK_PATH,
        registry_data: nil,
        output: DEFAULT_PACKS_DIR,
        protocol: nil,
        fixture: false,
        cache: DEFAULT_CACHE_DIR,
        release: nil,
        data_version: nil,
        no_report: false
      }
      help = false
      parser = OptionParser.new do |opts|
        opts.banner = 'Usage: talon-pipeline build [options]'
        opts.on('--lock PATH', 'Lock path (default: data/versions.lock.json)') do |value|
          options[:lock] = File.expand_path(value)
        end
        opts.on('--registry-data PATH', 'Offline registry JSON source') do |value|
          options[:registry_data] = File.expand_path(value)
        end
        opts.on('--output DIR', 'Output pack directory (default: data/packs)') do |value|
          options[:output] = File.expand_path(value)
        end
        opts.on('--protocol N', Integer, 'Build only this protocol from the lock') do |value|
          options[:protocol] = value
        end
        opts.on('--fixture', 'Use the built-in minimal fixture registry (not full MC data)') do
          options[:fixture] = true
        end
        opts.on('--cache DIR', 'Cache directory for metadata data_version lookup') do |value|
          options[:cache] = File.expand_path(value)
        end
        opts.on('--release VERSION', 'Explicit release for single-pack offline build') do |value|
          options[:release] = value
        end
        opts.on('--data-version N', Integer, 'Explicit data version for single-pack build') do |value|
          options[:data_version] = value
        end
        opts.on('--no-report', 'Do not write report.json (used for fixture generation)') do
          options[:no_report] = true
        end
        opts.on('-h', '--help', 'Show build help') { help = true }
      end
      parser.parse!(args)
      if help
        @stdout.puts parser
        return 0
      end
      raise UsageError, "unexpected arguments: #{args.join(' ')}" unless args.empty?
      if options[:fixture] && options[:registry_data]
        raise UsageError, '--fixture and --registry-data cannot be combined'
      end

      registry_source = if options[:registry_data]
                          RegistrySource.from_file(options[:registry_data], fixture: false)
                        else
                          RegistrySource.minimal_fixture
                        end
      if registry_source.fixture
        @stdout.puts '[build] using built-in minimal fixture registry ' \
                     '(offline fixture data, NOT full Minecraft registry data)'
      end

      builder = Builder.new(
        registry_source: registry_source,
        output_dir: options[:output],
        lock_path: options[:lock],
        cache_dir: options[:cache],
        clock: @clock
      )
      if options[:release]
        raise UsageError, '--release requires --protocol' if options[:protocol].nil?

        result = builder.build_single(
          protocol: options[:protocol],
          release: options[:release],
          data_version: options[:data_version],
          write_report: !options[:no_report]
        )
      else
        raise UsageError, '--data-version requires --release' unless options[:data_version].nil?

        protocols = options[:protocol] ? [options[:protocol]] : nil
        result = builder.build_all(protocols: protocols, write_report: !options[:no_report])
      end

      result.packs.each do |entry|
        @stdout.puts "[build] wrote #{entry['file']} (protocol #{entry['protocol']}, release #{entry['release']}, " \
                     "#{entry['modules']} modules, coverage complete)"
      end
      @stdout.puts "[build] wrote #{result.report_path}" if result.report_path
      0
    end

    def run_check(args)
      options = {
        lock: DEFAULT_LOCK_PATH,
        packs: DEFAULT_PACKS_DIR,
        offline: false,
        historical: @historical_path
      }
      help = false
      parser = OptionParser.new do |opts|
        opts.banner = 'Usage: talon-pipeline check [options]'
        opts.on('--lock PATH', 'Lock path (default: data/versions.lock.json)') do |value|
          options[:lock] = File.expand_path(value)
        end
        opts.on('--packs DIR', 'Pack directory (default: data/packs)') do |value|
          options[:packs] = File.expand_path(value)
        end
        opts.on('--offline', 'Accepted for clarity; check is always offline') do
          options[:offline] = true
        end
        opts.on('--historical PATH', 'Historical protocol map path') do |value|
          options[:historical] = File.expand_path(value)
        end
        opts.on('-h', '--help', 'Show check help') { help = true }
      end
      parser.parse!(args)
      if help
        @stdout.puts parser
        return 0
      end
      raise UsageError, "unexpected arguments: #{args.join(' ')}" unless args.empty?

      result = Checker.new(
        lock_path: options[:lock],
        packs_dir: options[:packs],
        historical_path: options[:historical]
      ).run
      if result.success?
        @stdout.puts "[check] OK: validated #{result.packs_checked} packs for #{result.protocols.length} protocols"
        0
      else
        result.errors.each { |error| @stderr.puts "error: #{error}" }
        1
      end
    end

    def run_compile(args)
      options = {
        cache: DEFAULT_CACHE_DIR,
        output: DEFAULT_PACKS_DIR,
        registry_data: nil,
        fixture: false,
        workers: 4
      }
      help = false
      parser = OptionParser.new do |opts|
        opts.banner = 'Usage: talon-pipeline compile [options]'
        opts.on('--cache DIR', 'Cache directory') { |value| options[:cache] = File.expand_path(value) }
        opts.on('--output DIR', 'Output directory (default: data/packs)') do |value|
          options[:output] = File.expand_path(value)
        end
        opts.on('--registry-data PATH', 'Offline registry JSON source') do |value|
          options[:registry_data] = File.expand_path(value)
        end
        opts.on('--fixture', 'Use built-in minimal fixture registry') { options[:fixture] = true }
        opts.on('--workers N', Integer, 'Download worker threads') { |value| options[:workers] = value }
        opts.on('-h', '--help', 'Show compile help') { help = true }
      end
      parser.parse!(args)
      if help
        @stdout.puts parser
        return 0
      end
      raise UsageError, "unexpected arguments: #{args.join(' ')}" unless args.empty?
      if options[:fixture] && options[:registry_data]
        raise UsageError, '--fixture and --registry-data cannot be combined'
      end

      registry_source = if options[:registry_data]
                          RegistrySource.from_file(options[:registry_data], fixture: false)
                        else
                          RegistrySource.minimal_fixture
                        end
      if registry_source.fixture
        @stdout.puts '[compile] using built-in minimal fixture registry ' \
                     '(offline fixture data, NOT full Minecraft registry data)'
      end

      downloader = Downloader.new(
        cache_dir: options[:cache],
        fetcher: @fetcher,
        sleeper: @sleeper,
        workers: options[:workers]
      )
      manifest, = downloader.fetch_manifest(VersionSync::DEFAULT_MANIFEST_URL)
      latest_release = manifest.dig('latest', 'release')
      if latest_release.nil? || latest_release.to_s.empty?
        raise ManifestError, 'Could not determine latest release from Mojang manifest'
      end
      versions = manifest['versions']
      raise ManifestError, 'Mojang version manifest has no versions array' unless versions.is_a?(Array)

      version_entry = versions.find { |entry| entry.is_a?(Hash) && entry['id'] == latest_release }
      unless version_entry
        raise ManifestError, "Could not find latest release #{latest_release}"
      end
      metadata_raw = downloader.fetch_bytes(version_entry.fetch('url'))
      metadata = begin
        parsed = JSON.parse(metadata_raw)
        raise ManifestError, "version metadata for #{latest_release} is not a JSON object" unless parsed.is_a?(Hash)

        parsed
      rescue JSON::ParserError => e
        raise ManifestError, "could not parse version metadata for #{latest_release}: #{e.message}"
      end

      protocol = metadata['protocol_version']
      if protocol.nil?
        resolver = ProtocolResolver.new(
          downloader: downloader,
          historical_path: @historical_path,
          protocol_map_url: @protocol_map_url,
          protocol_map_sha256: @protocol_map_sha256
        )
        protocol = resolver.resolve(latest_release)
      end
      protocol = Integer(protocol)
      raise ProtocolError, "invalid protocol #{protocol.inspect} for #{latest_release}" unless protocol.positive?

      data_version = metadata['world_version'] || metadata['data_version'] ||
                     metadata['worldVersion'] || metadata['dataVersion'] ||
                     registry_source.data_version || 0
      data_version = Integer(data_version)
      pack = Builder.pack_hash(
        registry_source: registry_source,
        protocol: protocol,
        release_version: latest_release,
        data_version: data_version
      )
      Coverage.validate!(pack, label: "protocol #{protocol} pack")
      bytes = PackEncoder.encode(pack)
      path = File.join(options[:output], "v#{protocol}.talon")
      TalonPipeline.atomic_write(path, bytes)
      @stdout.puts "[compile] wrote #{path} (release #{latest_release}, protocol #{protocol})"
      0
    end
  end
end
