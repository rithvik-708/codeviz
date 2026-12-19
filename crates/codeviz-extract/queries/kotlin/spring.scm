;; framework: Spring
;; requires: springframework

; @RequestMapping("/api/orders") on a controller class: a prefix for its functions.
(class_declaration
  (modifiers
    (annotation
      (constructor_invocation
        (user_type (type_identifier) @_a)
        (value_arguments . (value_argument . [(string_literal) (collection_literal)] @prefix)))))
  (#eq? @_a "RequestMapping")
  (#set! fact "prefix")) @scope

(class_declaration
  (modifiers
    (annotation
      (constructor_invocation
        (user_type (type_identifier) @_a)
        (value_arguments
          (value_argument . (simple_identifier) @_k . [(string_literal) (collection_literal)] @prefix)))))
  (#eq? @_a "RequestMapping")
  (#any-of? @_k "value" "path")
  (#set! fact "prefix")) @scope

; @GetMapping("/{id}") on a function.
(function_declaration
  (modifiers
    (annotation
      (constructor_invocation
        (user_type (type_identifier) @method)
        (value_arguments . (value_argument . [(string_literal) (collection_literal)] @path)))) @fact)
  (#any-of? @method "GetMapping" "PostMapping" "PutMapping" "PatchMapping" "DeleteMapping")
  (#set! fact "route"))

; @GetMapping(value = ["/{id}"]) / path = "/{id}"
(function_declaration
  (modifiers
    (annotation
      (constructor_invocation
        (user_type (type_identifier) @method)
        (value_arguments
          (value_argument . (simple_identifier) @_k . [(string_literal) (collection_literal)] @path)))) @fact)
  (#any-of? @method "GetMapping" "PostMapping" "PutMapping" "PatchMapping" "DeleteMapping")
  (#any-of? @_k "value" "path")
  (#set! fact "route"))

; @PostMapping: the class prefix alone.
(function_declaration
  (modifiers
    (annotation (user_type (type_identifier) @method)) @fact)
  (#any-of? @method "GetMapping" "PostMapping" "PutMapping" "PatchMapping" "DeleteMapping")
  (#set! fact "route"))

; @RequestMapping("/x") on a function: any method.
(function_declaration
  (modifiers
    (annotation
      (constructor_invocation
        (user_type (type_identifier) @_a)
        (value_arguments . (value_argument . (string_literal) @path)))) @fact)
  (#eq? @_a "RequestMapping")
  (#set! method "ANY")
  (#set! fact "route"))
