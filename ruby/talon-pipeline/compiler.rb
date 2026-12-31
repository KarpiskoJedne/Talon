# frozen_string_literal: true

require_relative 'lib/talon_pipeline'

# Backwards-compatible entry point for the original asset compiler workflow.
# New code should use TalonPipeline::VersionSync / Builder / CLI directly.
class TalonAssetPipeline
  ASSETS_DIR = File.join(TalonPipeline::REPO_ROOT, 'talon-assets')
  OUTPUT_DIR = TalonPipeline::DEFAULT_PACKS_DIR
  VERSION_MANIFEST_URL = TalonPipeline::VersionSync::DEFAULT_MANIFEST_URL

  def initialize(assets_dir: ASSETS_DIR, output_dir: OUTPUT_DIR, registry_source: nil, fetcher: nil)
    @assets_dir = assets_dir
    @output_dir = output_dir
    @registry_source = registry_source
    @fetcher = fetcher || TalonPipeline::HttpFetcher.new
    FileUtils.mkdir_p(@assets_dir)
    FileUtils.mkdir_p(@output_dir)
  end

  def fetch_version_manifest
    puts '[Talon Pipeline] Fetching official Minecraft version manifest from Mojang...'
    fetch_json(VERSION_MANIFEST_URL)
  end

  def fetch_json(url)
    JSON.parse(@fetcher.fetch(url))
  end

  def compile!
    puts '[Talon Pipeline] Starting automated fetch & compile pipeline...'

    manifest = fetch_version_manifest
    latest_release = manifest.dig('latest', 'release')
    raise TalonPipeline::ManifestError, 'Could not determine latest release from Mojang manifest' if latest_release.nil? || latest_release.to_s.empty?

    version_entry = Array(manifest['versions']).find { |v| v.is_a?(Hash) && v['id'] == latest_release }
    raise TalonPipeline::ManifestError, "Could not find latest release #{latest_release}" unless version_entry

    puts "[Talon Pipeline] Latest official release found: #{latest_release} (URL: #{version_entry['url']})"

    metadata = fetch_json(version_entry.fetch('url'))
    raise TalonPipeline::ManifestError, "version metadata for #{latest_release} is not a JSON object" unless metadata.is_a?(Hash)

    protocol = metadata['protocol_version']
    if protocol.nil?
      historical = TalonPipeline::ProtocolResolver.new(
        downloader: nil,
        historical_path: TalonPipeline::DEFAULT_HISTORICAL_PATH
      ).historical_map
      protocol = historical[latest_release.to_s]
      if protocol.nil?
        raise TalonPipeline::UnknownProtocolError,
              "Could not determine protocol for release #{latest_release}: version metadata has no " \
              'protocol_version and the release is absent from data/protocol/historical_releases.json. ' \
              'Refusing to guess a protocol number; run `talon-pipeline sync` so the pinned protocol map can resolve it.'
      end
    end
    protocol = Integer(protocol)
    raise TalonPipeline::ProtocolError, "invalid protocol #{protocol.inspect} for #{latest_release}" unless protocol.positive?

    registry_source = @registry_source || TalonPipeline::RegistrySource.minimal_fixture
    data_version = metadata['world_version'] || metadata['data_version'] ||
                   metadata['worldVersion'] || metadata['dataVersion'] ||
                   registry_source.data_version || 0
    pack = TalonPipeline::Builder.pack_hash(
      registry_source: registry_source,
      protocol: protocol,
      release_version: latest_release,
      data_version: Integer(data_version)
    )
    TalonPipeline::Coverage.validate!(pack, label: "protocol #{protocol} pack")

    path = File.join(@output_dir, "v#{protocol}.talon")
    TalonPipeline.atomic_write(path, encode_pack(pack))

    puts "[Talon Pipeline] Successfully compiled #{path} from official release #{latest_release}!"
    path
  end

  # Backwards-compatible encoder method. Emits format v2 (TAL2), never v1.
  def encode(version_data)
    data = version_data.each_with_object({}) { |(key, value), result| result[key.to_s] = value }
    modules = data['modules']
    if modules.nil?
      source = TalonPipeline::RegistrySource.new(
        {
          'blocks' => data.fetch('blocks'),
          'entities' => data.fetch('entities'),
          'mechanics' => data.fetch('mechanics'),
          'protocol_range' => {
            'min' => TalonPipeline::DEFAULT_MIN_PROTOCOL,
            'max' => TalonPipeline::DEFAULT_MAX_PROTOCOL
          }
        }
      )
      modules = TalonPipeline::DescriptorBuilder.build(source)
    end
    pack = {
      'protocol' => data.fetch('protocol'),
      'release_version' => data['release_version'] || data['version'] || '',
      'data_version' => data['data_version'] || 0,
      'blocks' => data.fetch('blocks'),
      'entities' => data.fetch('entities'),
      'mechanics' => data.fetch('mechanics'),
      'modules' => modules
    }
    TalonPipeline::PackEncoder.encode(pack)
  end

  private

  def encode_pack(pack)
    TalonPipeline::PackEncoder.encode(pack)
  end
end

if __FILE__ == $PROGRAM_NAME
  TalonAssetPipeline.new.compile!
end
