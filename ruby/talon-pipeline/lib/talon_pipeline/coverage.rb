# frozen_string_literal: true

module TalonPipeline
  # Descriptor coverage checks shared by the builder and the offline checker.
  module Coverage
    module_function

    def required_modules(pack)
      blocks = pack['blocks'] || {}
      entities = pack['entities'] || {}
      mechanics = pack['mechanics'] || {}

      block_ids = blocks.keys.map { |name| "block:#{TalonPipeline.unqualified_name(name)}" }
      mob_ids = entities.keys.map { |name| "mob:#{TalonPipeline.unqualified_name(name)}" }
      mechanic_ids = mechanics.keys.map { |key| "mechanic:#{TalonPipeline.unqualified_name(key)}" }
      { 'blocks' => block_ids, 'entities' => mob_ids, 'mechanics' => mechanic_ids }
    end

    def evaluate(pack)
      modules = pack['modules'] || []
      module_ids = modules.each_with_object({}) do |descriptor, result|
        result[descriptor['id'].to_s] = descriptor['kind'].to_s
      end

      required = required_modules(pack)
      expected_kind = { 'blocks' => 'block', 'entities' => 'mob', 'mechanics' => 'mechanic' }
      coverage = {}
      all_missing = []

      required.each do |category, ids|
        missing = ids.reject do |id|
          module_ids[id] == expected_kind.fetch(category)
        end.uniq.sort
        all_missing.concat(missing)
        coverage[category] = {
          'total' => ids.length,
          'covered' => ids.length - ids.count { |id| missing.include?(id) },
          'missing_modules' => missing
        }
      end

      coverage['missing_modules'] = all_missing.uniq.sort
      coverage['complete'] = all_missing.empty?
      coverage
    end

    def validate!(pack, label: 'pack')
      coverage = evaluate(pack)
      return coverage if coverage['complete']

      raise CoverageError,
            "#{label} is missing module descriptors for: #{coverage['missing_modules'].join(', ')}"
    end
  end
end
