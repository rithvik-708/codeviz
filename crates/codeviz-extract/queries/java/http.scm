;; requires: RestTemplate | WebClient | RestClient | FeignClient | HttpClient | HttpRequest

; restTemplate.getForObject(url, Order.class) / postForEntity(url, body, ...)
(method_invocation
  name: (identifier) @method
  arguments: (argument_list . (_) @target)
  (#any-of? @method "getForObject" "getForEntity" "postForObject" "postForEntity" "postForLocation" "put" "delete" "patchForObject")
  (#set! requires "RestTemplate")
  (#set! fact "call")
  (#set! protocol "http")
  (#set! client "RestTemplate")) @fact

; restTemplate.exchange(url, HttpMethod.POST, entity, Order.class)
(method_invocation
  name: (identifier) @_e
  arguments: (argument_list . (_) @target . (field_access) @method)
  (#eq? @_e "exchange")
  (#set! requires "RestTemplate")
  (#set! fact "call")
  (#set! protocol "http")
  (#set! client "RestTemplate")) @fact

; webClient.get().uri("http://inventory/items") / restClient.post().uri(...)
(method_invocation
  object: (method_invocation name: (identifier) @method)
  name: (identifier) @_u
  arguments: (argument_list . (_) @target)
  (#eq? @_u "uri")
  (#any-of? @method "get" "post" "put" "patch" "delete" "head")
  (#set! fact "call")
  (#set! protocol "http")
  (#set! client "WebClient")) @fact

; @FeignClient(name = "inventory", url = "http://inventory:8080")
(annotation
  name: (identifier) @_f
  arguments: (annotation_argument_list
    (element_value_pair key: (identifier) @_k value: (string_literal) @target))
  (#eq? @_f "FeignClient")
  (#eq? @_k "url")
  (#set! fact "call")
  (#set! protocol "http")
  (#set! method "ANY")
  (#set! client "Feign")) @fact

; java.net.http: HttpRequest.newBuilder().uri(URI.create("http://..."))
(method_invocation
  object: (identifier) @_u
  name: (identifier) @_c
  arguments: (argument_list . (string_literal) @target)
  (#eq? @_u "URI")
  (#eq? @_c "create")
  (#set! requires "HttpRequest")
  (#set! fact "call")
  (#set! protocol "http")
  (#set! client "java.net.http")) @fact
