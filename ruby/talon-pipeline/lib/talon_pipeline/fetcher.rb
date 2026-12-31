# frozen_string_literal: true

require 'net/http'
require 'uri'

module TalonPipeline
  # Small network boundary. Tests inject a fake object responding to #fetch(url)
  # that returns the response body as a binary String.
  class HttpFetcher
    MAX_REDIRECTS = 5

    def initialize(open_timeout: 15, read_timeout: 60, user_agent: "talon-pipeline/#{VERSION}")
      @open_timeout = open_timeout
      @read_timeout = read_timeout
      @user_agent = user_agent
    end

    def fetch(url)
      uri = parse_uri(url)
      MAX_REDIRECTS.times do
        response = request(uri)
        case response
        when Net::HTTPSuccess
          return response.body.to_s.b
        when Net::HTTPRedirection
          location = response['location']
          raise FetchError, "redirect without Location from #{uri}" if location.nil? || location.empty?

          uri = parse_uri(URI.join(uri.to_s, location).to_s)
        else
          raise FetchError, "HTTP #{response.code} #{response.message} fetching #{uri}"
        end
      end
      raise FetchError, "too many redirects fetching #{url}"
    rescue FetchError
      raise
    rescue StandardError => e
      raise FetchError, "failed to fetch #{url}: #{e.class}: #{e.message}"
    end

    private

    def parse_uri(url)
      uri = URI.parse(url.to_s)
      raise FetchError, "unsupported URL #{url.inspect}" unless %w[http https].include?(uri.scheme) && uri.host

      uri
    rescue URI::InvalidURIError => e
      raise FetchError, "invalid URL #{url.inspect}: #{e.message}"
    end

    def request(uri)
      http = Net::HTTP.new(uri.host, uri.port)
      http.use_ssl = uri.scheme == 'https'
      http.open_timeout = @open_timeout
      http.read_timeout = @read_timeout
      http.write_timeout = @read_timeout if http.respond_to?(:write_timeout=)
      request = Net::HTTP::Get.new(uri.request_uri)
      request['User-Agent'] = @user_agent
      request['Cache-Control'] = 'no-cache'
      request['Pragma'] = 'no-cache'
      http.request(request)
    end
  end
end
