;; framework: Flask
;; requires: flask

; @app.route("/x", methods=["GET", "POST"]): GET unless methods= says otherwise
(decorated_definition
  (decorator
    (call
      function: (attribute
        object: (identifier) @router
        attribute: (identifier) @_m)
      arguments: (argument_list . (string) @path) @args)) @fact
  definition: (function_definition name: (identifier) @handler)
  (#eq? @_m "route")
  (#set! fact "route")
  (#set! method "GET")
  (#set! methods_kw "methods"))

; @bp.get("/x") (Flask 2+)
(decorated_definition
  (decorator
    (call
      function: (attribute
        object: (identifier) @router
        attribute: (identifier) @method)
      arguments: (argument_list . (string) @path))) @fact
  definition: (function_definition name: (identifier) @handler)
  (#any-of? @method "get" "post" "put" "patch" "delete")
  (#set! fact "route"))

; bp = Blueprint("orders", __name__, url_prefix="/orders")
(assignment
  left: (identifier) @router
  right: (call
    function: [(identifier) (attribute)] @_f
    arguments: (argument_list
      (keyword_argument name: (identifier) @_k value: (string) @prefix)))
  (#match? @_f "Blueprint$")
  (#eq? @_k "url_prefix")
  (#set! fact "prefix"))

; app.register_blueprint(bp, url_prefix="/api")
(call
  function: (attribute attribute: (identifier) @_m)
  arguments: (argument_list
    . (_) @target
    (keyword_argument name: (identifier) @_k value: (string) @prefix))
  (#eq? @_m "register_blueprint")
  (#eq? @_k "url_prefix")
  (#set! fact "mount")) @fact

; Flask-RESTful: api.add_resource(OrderResource, "/orders/<int:id>")
(call
  function: (attribute attribute: (identifier) @_m)
  arguments: (argument_list . (identifier) @handler . (string) @path)
  (#eq? @_m "add_resource")
  (#set! fact "route")
  (#set! method "ANY")) @fact
