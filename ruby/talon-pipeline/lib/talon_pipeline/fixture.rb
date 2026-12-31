# frozen_string_literal: true

module TalonPipeline
  # Deterministic builders for the checked-in v779 (v2) and v765 (v3) fixtures.
  module Fixture
    V779_PROTOCOL = 779
    V779_RELEASE = '26.4.1'
    V779_DATA_VERSION = 5141

    V765_PROTOCOL = 765
    V765_RELEASE = '1.20.4'
    V765_DATA_VERSION = 3700

    module_function

    def v779_pack(registry_source: RegistrySource.minimal_fixture)
      Builder.pack_hash(
        registry_source: registry_source,
        protocol: V779_PROTOCOL,
        release_version: V779_RELEASE,
        data_version: V779_DATA_VERSION
      )
    end

    def v779_bytes(registry_source: RegistrySource.minimal_fixture)
      PackEncoder.encode(v779_pack(registry_source: registry_source))
    end

    def v765_pack(registry_source: RegistrySource.minecraft_1_20_4_fixture)
      Builder.pack_hash(
        registry_source: registry_source,
        protocol: V765_PROTOCOL,
        release_version: V765_RELEASE,
        data_version: registry_source.data_version || V765_DATA_VERSION
      )
    end

    def v765_bytes(registry_source: RegistrySource.minecraft_1_20_4_fixture)
      PackEncoder.encode(v765_pack(registry_source: registry_source))
    end
  end
end
