# frozen_string_literal: true

require 'json'
require 'optparse'

module TalonScript
  class CLI
    DEFAULT_TIMEOUT = 5.0

    def initialize(stdout: $stdout, stderr: $stderr, env: ENV, client_factory: nil)
      @stdout = stdout
      @stderr = stderr
      @env = env
      @client_factory = client_factory
    end

    def run(argv)
      args = argv.dup
      global = parse_global!(args)
      if global[:version]
        @stdout.puts VERSION
        return 0
      end
      if global[:help] || args.empty?
        @stdout.puts help_text
        return 0
      end

      command = args.shift
      client = nil
      begin
        case command
        when 'hello'
          client = connect_client(global)
          run_hello(client, args)
        when 'apply'
          client = connect_client(global)
          run_apply(client, args)
        when 'watch', 'events'
          client = connect_client(global)
          run_watch(client, args, global)
        when 'run'
          client = connect_client(global)
          run_sidecar(client, args, global)
        when 'help'
          @stdout.puts help_text
          0
        when 'version'
          @stdout.puts VERSION
          0
        else
          raise UsageError, "unknown command #{command.inspect}\n\n#{help_text}"
        end
      ensure
        client&.close
      end
    rescue OptionParser::ParseError, ArgumentError, UsageError, ConfigError => e
      @stderr.puts "error: #{e.message}"
      2
    rescue Error => e
      @stderr.puts "error: #{e.message}"
      1
    end

    private

    def parse_global!(args)
      global = { socket: nil, timeout: DEFAULT_TIMEOUT, help: false, version: false }
      loop do
        arg = args.first
        case arg
        when '--socket'
          args.shift
          value = args.shift
          raise UsageError, '--socket requires a path' if value.nil? || value.empty?

          global[:socket] = value
        when /\A--socket=(.*)\z/
          args.shift
          value = Regexp.last_match(1)
          raise UsageError, '--socket requires a path' if value.empty?

          global[:socket] = value
        when '--timeout'
          args.shift
          value = args.shift
          raise UsageError, '--timeout requires a positive number of seconds' if value.nil?

          global[:timeout] = parse_timeout(value)
        when /\A--timeout=(.*)\z/
          args.shift
          global[:timeout] = parse_timeout(Regexp.last_match(1))
        when '-h', '--help'
          args.shift
          global[:help] = true
          break
        when '--version', '-v'
          args.shift
          global[:version] = true
          break
        else
          break
        end
      end
      global
    end

    def parse_timeout(value)
      timeout = Float(value)
      raise UsageError, '--timeout must be positive' unless timeout.positive?

      timeout
    rescue ArgumentError
      raise UsageError, "invalid timeout #{value.inspect}"
    end

    def connect_client(global)
      socket = global[:socket] || @env['TALON_CONTROL_SOCKET']
      if socket.nil? || socket.empty?
        raise UsageError, 'no control socket configured; pass --socket PATH or set TALON_CONTROL_SOCKET'
      end

      if @client_factory
        @client_factory.call(socket, global[:timeout])
      else
        Client.new(socket_path: socket, timeout: global[:timeout]).connect!
      end
    end

    def run_hello(client, args)
      options = { client: 'talon-script' }
      help = false
      parser = OptionParser.new do |opts|
        opts.banner = 'Usage: talon-script [--socket PATH] hello [--client NAME]'
        opts.on('--client NAME', 'Client name sent in the hello message') { |value| options[:client] = value }
        opts.on('-h', '--help', 'Show hello help') { help = true }
      end
      parser.parse!(args)
      if help
        @stdout.puts parser
        return 0
      end
      raise UsageError, "unexpected arguments: #{args.join(' ')}" unless args.empty?

      emit(client.hello(client: options[:client]))
      0
    end

    def run_apply(client, args)
      options = { config: nil, overrides: [], live: false, request_id: nil }
      help = false
      parser = OptionParser.new do |opts|
        opts.banner = 'Usage: talon-script [--socket PATH] apply [--config FILE] [--set ID=on|off ...] [--live]'
        opts.on('--config FILE', 'JSON sidecar action file') { |value| options[:config] = value }
        opts.on('--set ID=on|off', 'Enable or disable one module; may be repeated') do |value|
          options[:overrides] << value
        end
        opts.on('--live', 'Request a live toggle (atomic; unsupported modules fail cleanly)') do
          options[:live] = true
        end
        opts.on('--request-id ID', 'Explicit apply request_id') { |value| options[:request_id] = value }
        opts.on('-h', '--help', 'Show apply help') { help = true }
      end
      parser.parse!(args)
      if help
        @stdout.puts parser
        return 0
      end
      raise UsageError, "unexpected arguments: #{args.join(' ')}" unless args.empty?

      config = options[:config] ? Config.from_file(options[:config]) : Config.new
      config = config.with_overrides(options[:overrides])
      config = config.with_live(options[:live])
      raise UsageError, 'apply requires at least one module (--config or --set)' if config.modules.empty?

      result = client.apply(
        modules: config.modules,
        live: config.live,
        request_id: options[:request_id]
      )
      emit(result)
      result['ok'] ? 0 : 1
    end

    def run_watch(client, args, _global)
      options = { events: [], count: nil }
      help = false
      parser = OptionParser.new do |opts|
        opts.banner = 'Usage: talon-script [--socket PATH] watch --event NAME [--event NAME ...] [--count N]'
        opts.on('--event NAME', 'Event name to subscribe to; may be repeated') do |value|
          options[:events] << value
        end
        opts.on('--events A,B', 'Comma-separated event names') do |value|
          options[:events].concat(value.split(',').map(&:strip).reject(&:empty?))
        end
        opts.on('--count N', Integer, 'Stop after receiving N events') { |value| options[:count] = value }
        opts.on('-h', '--help', 'Show watch help') { help = true }
      end
      parser.parse!(args)
      if help
        @stdout.puts parser
        return 0
      end
      raise UsageError, "unexpected arguments: #{args.join(' ')}" unless args.empty?
      raise UsageError, 'watch requires at least one --event' if options[:events].empty?
      raise UsageError, '--count must not be negative' if options[:count] && options[:count].negative?

      emit(client.subscribe(events: options[:events].uniq))
      return 0 if options[:count] == 0

      follow_events(client, options[:count])
    end

    def run_sidecar(client, args, _global)
      options = { config: nil, overrides: [], live: false, follow: false, count: nil }
      help = false
      parser = OptionParser.new do |opts|
        opts.banner = 'Usage: talon-script [--socket PATH] run --config FILE [--set ID=on|off ...] [--live] [--follow] [--count N]'
        opts.on('--config FILE', 'JSON sidecar action file (required)') { |value| options[:config] = value }
        opts.on('--set ID=on|off', 'Enable or disable one module; may be repeated') do |value|
          options[:overrides] << value
        end
        opts.on('--live', 'Request live toggles for this run') { options[:live] = true }
        opts.on('--follow', 'Continue streaming subscribed events until interrupted') { options[:follow] = true }
        opts.on('--count N', Integer, 'Stop after N followed events') { |value| options[:count] = value }
        opts.on('-h', '--help', 'Show run help') { help = true }
      end
      parser.parse!(args)
      if help
        @stdout.puts parser
        return 0
      end
      raise UsageError, "unexpected arguments: #{args.join(' ')}" unless args.empty?
      raise UsageError, 'run requires --config FILE' if options[:config].nil?
      raise UsageError, '--count must not be negative' if options[:count] && options[:count].negative?

      config = Config.from_file(options[:config])
      config = config.with_overrides(options[:overrides])
      config = config.with_live(options[:live])

      emit(client.hello(client: config.client_name))
      unless config.modules.empty?
        result = client.apply(modules: config.modules, live: config.live)
        emit(result)
        return 1 unless result['ok']
      end

      if config.subscribe.any?
        emit(client.subscribe(events: config.subscribe))
      elsif options[:follow] || !options[:count].nil?
        raise UsageError, '--follow requires at least one subscribe event in the config file'
      end

      return 0 unless options[:follow] || !options[:count].nil?

      follow_events(client, options[:count])
    end

    def follow_events(client, count)
      received = 0
      loop do
        event = client.read_event(timeout: nil)
        emit(event)
        received += 1
        return 0 if count && received >= count
      end
    rescue Interrupt
      0
    end

    def emit(object)
      @stdout.puts(JSON.generate(object))
      @stdout.flush if @stdout.respond_to?(:flush)
    end

    def help_text
      <<~HELP
        Usage: talon-script [global options] <command> [options]

        Global options:
          --socket PATH     Talon control Unix socket (default: $TALON_CONTROL_SOCKET)
          --timeout SECONDS Timeout for hello/apply/subscribe responses (default: #{DEFAULT_TIMEOUT})
          -v, --version     Print version
          -h, --help        Show this help

        Commands:
          hello             Send hello and print the runtime's enabled modules
          apply             Atomically apply module requests from --config and/or --set
          watch             Subscribe to events and print each event as a JSON line
          run               Run the sidecar action file (hello, apply, subscribe, optional --follow)
          version           Print version
          help              Show this help

        Every command emits newline-delimited JSON on stdout. The sidecar never
        requires events to make progress; disconnect leaves the last accepted
        module state active in the Rust runtime.
      HELP
    end
  end
end
