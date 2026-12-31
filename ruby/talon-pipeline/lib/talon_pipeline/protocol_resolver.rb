# frozen_string_literal: true

require 'json'
require 'digest'

module TalonPipeline
  # Resolves Minecraft release names to numeric protocols.
  #
  # The curated historical map is the offline source of truth for known
  # releases. Releases newer than the map are resolved only through the pinned
  # PrismarineJS minecraft-data protocolVersions.json snapshot; Talon never
  # guesses a protocol number.
  class ProtocolResolver
    PINNED_PROTOCOL_MAP_URL =
      'https://raw.githubusercontent.com/PrismarineJS/minecraft-data/' \
      '0472b895985a7be903a86dfd8ce814c1edb8d8d2/data/pc/common/protocolVersions.json'
    PINNED_PROTOCOL_MAP_SHA256 =
      'd140d92be9b9f0d75094cb3f544053f165a67c15cc35e45da910195cd8badd59'.freeze

    attr_reader :historical_path, :protocol_map_url, :protocol_map_sha256, :protocol_map_cache_path

    def initialize(downloader:, historical_path: DEFAULT_HISTORICAL_PATH,
                   protocol_map_url: PINNED_PROTOCOL_MAP_URL,
                   protocol_map_sha256: PINNED_PROTOCOL_MAP_SHA256,
                   protocol_map_cache_path: nil)
      @downloader = downloader
      @historical_path = historical_path
      @protocol_map_url = protocol_map_url
      @protocol_map_sha256 = protocol_map_sha256
      @protocol_map_cache_path = protocol_map_cache_path || downloader&.protocol_map_path
      @historical = nil
      @pinned_map = nil
      @pinned_used = false
    end

    def resolve(version)
      version = version.to_s
      historical = historical_map
      return historical[version] if historical.key?(version)

      @pinned_used = true
      pinned = pinned_map
      return pinned[version] if pinned.key?(version)

      raise UnknownProtocolError,
            "Unknown Minecraft protocol for release #{version}: not present in #{historical_path} " \
            "and not found in pinned protocol map #{protocol_map_url}. " \
            'Refusing to guess a protocol number; update data/protocol/historical_releases.json ' \
            'or provide a release whose protocol is documented.'
    end

    def pinned_used?
      @pinned_used
    end

    def historical_data
      @historical_data ||= load_historical_data
    end

    def historical_map
      @historical ||= build_historical_map(historical_data)
    end

    def pinned_map
      @pinned_map ||= load_pinned_map
    end

    private

    def load_historical_data
      raw = File.binread(@historical_path)
      parsed = JSON.parse(raw)
      raise ProtocolError, "historical protocol map #{@historical_path} is not a JSON object" unless parsed.is_a?(Hash)

      parsed
    rescue Errno::ENOENT
      raise ProtocolError, "historical protocol map not found at #{@historical_path}"
    rescue JSON::ParserError => e
      raise ProtocolError, "could not parse historical protocol map #{@historical_path}: #{e.message}"
    end

    def build_historical_map(data)
      releases = data['releases']
      raise ProtocolError, "historical protocol map #{@historical_path} has no releases array" unless releases.is_a?(Array)

      releases.each_with_object({}) do |entry, map|
        next unless entry.is_a?(Hash)

        version = entry['version']
        protocol = entry['protocol']
        next if version.nil? || protocol.nil?

        validate_protocol!(protocol, "historical release #{version}")
        map[version.to_s] = Integer(protocol)
      end
    end

    def load_pinned_map
      if @downloader.nil?
        raise UnknownProtocolError,
              "Unknown Minecraft protocol: pinned protocol map resolver is unavailable here " \
              "(no downloader configured). Refusing to guess a protocol number; run " \
              '`talon-pipeline sync` to resolve protocols through the pinned map.'
      end
      begin
        status = @downloader.ensure_file(
          path: @protocol_map_cache_path,
          url: @protocol_map_url,
          sha256: @protocol_map_sha256,
          label: 'pinned protocol map'
        )
      rescue Error => e
        raise UnknownProtocolError,
              "Unknown Minecraft protocol: pinned protocol map could not be fetched from " \
              "#{@protocol_map_url} (#{e.message}). Refusing to guess a protocol number."
      end

      raw = File.binread(@protocol_map_cache_path)
      parsed = JSON.parse(raw)
      entries = if parsed.is_a?(Array)
                  parsed
                elsif parsed.is_a?(Hash)
                  parsed['versions'] || parsed['releases'] || parsed['protocolVersions']
                end
      unless entries.is_a?(Array)
        raise ProtocolError, "pinned protocol map at #{@protocol_map_cache_path} has an unexpected shape"
      end

      entries.each_with_object({}) do |entry, map|
        next unless entry.is_a?(Hash)

        version = entry['minecraftVersion'] || entry['minecraft_version'] || entry['id']
        protocol = entry['version'] || entry['protocol'] || entry['protocolVersion'] || entry['protocol_version']
        next if version.nil? || protocol.nil?

        validate_protocol!(protocol, "pinned protocol map entry #{version}")
        map[version.to_s] = Integer(protocol)
      end
    rescue JSON::ParserError => e
      raise ProtocolError, "could not parse pinned protocol map: #{e.message}"
    rescue Errno::ENOENT
      raise ProtocolError, "pinned protocol map was not cached at #{@protocol_map_cache_path}"
    end

    def validate_protocol!(protocol, label)
      value = Integer(protocol)
      raise ProtocolError, "invalid protocol #{protocol.inspect} for #{label}" unless value.positive? && value <= 0xFFFF_FFFF

      value
    rescue ArgumentError, TypeError
      raise ProtocolError, "invalid protocol #{protocol.inspect} for #{label}"
    end
  end
end
