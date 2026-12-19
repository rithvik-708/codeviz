;; framework: NestJS
;; requires: @nestjs

; @Controller("orders") export class OrdersController { ... }
(export_statement
  decorator: (decorator
    (call_expression
      function: (identifier) @_c
      arguments: (arguments . (string) @prefix)))
  declaration: (class_declaration) @scope
  (#eq? @_c "Controller")
  (#set! fact "prefix"))

(class_declaration
  decorator: (decorator
    (call_expression
      function: (identifier) @_c
      arguments: (arguments . (string) @prefix)))
  (#eq? @_c "Controller")
  (#set! fact "prefix")) @scope

; @Get(":id") / @Post() on a controller method
(decorator
  (call_expression
    function: (identifier) @method
    arguments: (arguments (string)? @path))
  (#any-of? @method "Get" "Post" "Put" "Patch" "Delete" "Options" "Head" "All")
  (#set! fact "route")) @fact
