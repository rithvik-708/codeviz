;; framework: Spring
;; requires: springframework

; @RequestMapping("/api/orders") on a controller class: a prefix for its methods.
(class_declaration
  (modifiers
    (annotation
      name: (identifier) @_a
      arguments: (annotation_argument_list . [(string_literal) (element_value_array_initializer)] @prefix)))
  (#eq? @_a "RequestMapping")
  (#set! fact "prefix")) @scope

(class_declaration
  (modifiers
    (annotation
      name: (identifier) @_a
      arguments: (annotation_argument_list
        (element_value_pair
          key: (identifier) @_k
          value: [(string_literal) (element_value_array_initializer)] @prefix))))
  (#eq? @_a "RequestMapping")
  (#any-of? @_k "value" "path")
  (#set! fact "prefix")) @scope

; @GetMapping("/{id}") / @GetMapping({"/a", "/b"}) on a method.
(method_declaration
  (modifiers
    (annotation
      name: (identifier) @method
      arguments: (annotation_argument_list . [(string_literal) (element_value_array_initializer)] @path)) @fact)
  (#any-of? @method "GetMapping" "PostMapping" "PutMapping" "PatchMapping" "DeleteMapping")
  (#set! fact "route"))

; @GetMapping(value = "/{id}", produces = ...) / path = "/{id}"
(method_declaration
  (modifiers
    (annotation
      name: (identifier) @method
      arguments: (annotation_argument_list
        (element_value_pair
          key: (identifier) @_k
          value: [(string_literal) (element_value_array_initializer)] @path))) @fact)
  (#any-of? @method "GetMapping" "PostMapping" "PutMapping" "PatchMapping" "DeleteMapping")
  (#any-of? @_k "value" "path")
  (#set! fact "route"))

; @PostMapping: the class prefix alone.
(method_declaration
  (modifiers
    (marker_annotation name: (identifier) @method) @fact)
  (#any-of? @method "GetMapping" "PostMapping" "PutMapping" "PatchMapping" "DeleteMapping")
  (#set! fact "route"))

; @RequestMapping("/x") on a method: any method.
(method_declaration
  (modifiers
    (annotation
      name: (identifier) @_a
      arguments: (annotation_argument_list . (string_literal) @path)) @fact)
  (#eq? @_a "RequestMapping")
  (#set! method "ANY")
  (#set! fact "route"))

; @RequestMapping(value = "/x", method = RequestMethod.PUT)
(method_declaration
  (modifiers
    (annotation
      name: (identifier) @_a
      arguments: (annotation_argument_list
        (element_value_pair
          key: (identifier) @_k
          value: [(string_literal) (element_value_array_initializer)] @path)
        (element_value_pair
          key: (identifier) @_m
          value: (field_access) @method))) @fact)
  (#eq? @_a "RequestMapping")
  (#any-of? @_k "value" "path")
  (#eq? @_m "method")
  (#set! fact "route"))
