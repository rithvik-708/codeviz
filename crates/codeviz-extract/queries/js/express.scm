;; framework: Express
;; requires: "express" | 'express'

; app.get("/orders/:id", auth, getOrder) / router.post(...): path plus a handler
(call_expression
  function: (member_expression
    object: (identifier) @router
    property: (property_identifier) @method)
  arguments: (arguments . [(string) (template_string)] @path . (_))
  (#match? @path "^.[/*]")
  (#any-of? @method "get" "post" "put" "patch" "delete" "options" "head" "all")
  (#not-any-of? @router "axios" "http" "https" "fetch" "api" "client" "request" "superagent" "got" "ky" "res" "req" "map" "cache" "redis" "params" "searchParams" "headers" "store" "config" "process" "url" "query" "cookies" "session")
  (#set! fact "route")) @fact

; app.use("/api", ordersRouter)
(call_expression
  function: (member_expression
    object: (identifier)
    property: (property_identifier) @_u)
  arguments: (arguments . [(string) (template_string)] @prefix (_) @target .)
  (#eq? @_u "use")
  (#set! fact "mount")) @fact
