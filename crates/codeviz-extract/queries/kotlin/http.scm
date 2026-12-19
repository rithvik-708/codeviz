;; requires: RestTemplate | WebClient | RestClient | FeignClient

; restTemplate.getForObject("http://...", Order::class.java)
(call_expression
  (navigation_expression
    (navigation_suffix (simple_identifier) @method))
  (call_suffix (value_arguments . (value_argument . (_) @target)))
  (#any-of? @method "getForObject" "getForEntity" "postForObject" "postForEntity" "postForLocation" "put" "delete" "patchForObject")
  (#set! requires "RestTemplate")
  (#set! fact "call")
  (#set! protocol "http")
  (#set! client "RestTemplate")) @fact

; webClient.get().uri("http://inventory/items")
(call_expression
  (navigation_expression
    (call_expression
      (navigation_expression (navigation_suffix (simple_identifier) @method)))
    (navigation_suffix (simple_identifier) @_u))
  (call_suffix (value_arguments . (value_argument . (_) @target)))
  (#eq? @_u "uri")
  (#any-of? @method "get" "post" "put" "patch" "delete" "head")
  (#set! fact "call")
  (#set! protocol "http")
  (#set! client "WebClient")) @fact

; @FeignClient(name = "inventory", url = "http://inventory:8080")
(annotation
  (constructor_invocation
    (user_type (type_identifier) @_f)
    (value_arguments
      (value_argument . (simple_identifier) @_k . (string_literal) @target)))
  (#eq? @_f "FeignClient")
  (#eq? @_k "url")
  (#set! fact "call")
  (#set! protocol "http")
  (#set! method "ANY")
  (#set! client "Feign")) @fact
