# frozen_string_literal: true

module TalonPipeline
  # Deterministic builder for the checked-in v779 v2 fixture.
  module Fixture
    V779_PROTOCOL = 779
    V779_RELEASE = '26.4.1'
    V779_DATA_VERSION = 5141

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
  end
end
