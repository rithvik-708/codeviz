;; grammars: tsx | javascript
; React function components: a capitalized function that renders JSX (the
; engine drops ones without JSX). It records what the component renders and
; the calls that run when it renders.

; function Orders() { ... }   export default function Page() { ... }
(function_declaration
  name: (identifier) @name
  (#match? @name "^[A-Z]")
  (#set! fact "component")) @fact

; const Orders = () => ...   const Orders = function () { ... }
(variable_declarator
  name: (identifier) @name
  value: [(arrow_function) (function_expression)] @fact
  (#match? @name "^[A-Z]")
  (#set! fact "component"))
