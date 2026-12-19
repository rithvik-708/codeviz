;; framework: Fastify
;; requires: "fastify" | 'fastify' | FastifyInstance | FastifyPluginAsync | FastifyPluginCallback

; app.get("/v1/models", handler) / fastify.post("/x", { schema }, handler)
(call_expression
  function: (member_expression
    object: (identifier) @router
    property: (property_identifier) @method)
  arguments: (arguments . [(string) (template_string)] @path . (_))
  (#match? @path "^.[/*]")
  (#any-of? @method "get" "post" "put" "patch" "delete" "options" "head" "all")
  (#not-any-of? @router "axios" "http" "https" "fetch" "api" "client" "request" "got" "ky" "reply" "request" "map" "cache" "redis" "params" "searchParams" "headers" "store" "config" "process" "url" "query" "cookies" "session")
  (#set! fact "route")) @fact

; app.route({ method: "GET", url: "/x", handler })
(call_expression
  function: (member_expression property: (property_identifier) @_r)
  arguments: (arguments
    (object
      (pair key: (property_identifier) @_m value: [(string) (array)] @method)
      (pair key: (property_identifier) @_u value: (string) @path)))
  (#eq? @_r "route")
  (#eq? @_m "method")
  (#eq? @_u "url")
  (#set! fact "route")) @fact

; app.register(routes, { prefix: "/v1" })
(call_expression
  function: (member_expression property: (property_identifier) @_r)
  arguments: (arguments
    . (_) @target
    (object (pair key: (property_identifier) @_p value: (string) @prefix)))
  (#eq? @_r "register")
  (#eq? @_p "prefix")
  (#set! fact "mount")) @fact
