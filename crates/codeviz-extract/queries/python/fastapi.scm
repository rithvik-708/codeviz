;; framework: FastAPI
;; requires: fastapi

; @app.get("/items/{id}") / @router.post("") / @app.api_route("/x", methods=["GET"])
(decorated_definition
  (decorator
    (call
      function: (attribute
        object: (identifier) @router
        attribute: (identifier) @method)
      arguments: (argument_list . (string) @path) @args)) @fact
  definition: (function_definition name: (identifier) @handler)
  (#any-of? @method "get" "post" "put" "patch" "delete" "options" "head" "api_route")
  (#set! fact "route")
  (#set! methods_kw "methods"))

; router = APIRouter(prefix="/orders")
(assignment
  left: (identifier) @router
  right: (call
    function: [(identifier) (attribute)] @_f
    arguments: (argument_list
      (keyword_argument name: (identifier) @_k value: (string) @prefix)))
  (#match? @_f "APIRouter$")
  (#eq? @_k "prefix")
  (#set! fact "prefix"))

; app.include_router(orders.router, prefix="/api")
(call
  function: (attribute attribute: (identifier) @_m)
  arguments: (argument_list
    . (_) @target
    (keyword_argument name: (identifier) @_k value: (string) @prefix))
  (#eq? @_m "include_router")
  (#eq? @_k "prefix")
  (#set! fact "mount")) @fact
