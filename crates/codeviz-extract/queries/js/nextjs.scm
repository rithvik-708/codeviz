;; framework: Next.js
;; unit_framework: Next.js

; App Router handlers: app/**/route.ts exporting GET, POST, ...
(export_statement
  declaration: (function_declaration name: (identifier) @method)
  (#any-of? @method "GET" "POST" "PUT" "PATCH" "DELETE" "HEAD" "OPTIONS")
  (#set! fact "route")
  (#set! path_from "nextjs-app")) @fact

(export_statement
  declaration: (lexical_declaration
    (variable_declarator name: (identifier) @method))
  (#any-of? @method "GET" "POST" "PUT" "PATCH" "DELETE" "HEAD" "OPTIONS")
  (#set! fact "route")
  (#set! path_from "nextjs-app")) @fact

; export { handler as GET, handler as POST }
(export_statement
  (export_clause
    (export_specifier alias: (identifier) @method))
  (#any-of? @method "GET" "POST" "PUT" "PATCH" "DELETE" "HEAD" "OPTIONS")
  (#set! fact "route")
  (#set! path_from "nextjs-app")) @fact

; Pages Router API: pages/api/**: export default handler
(export_statement
  "default"
  (#set! fact "route")
  (#set! method "ANY")
  (#set! path_from "nextjs-pages-api")) @fact

; Pages: app/**/page.tsx or pages/** with a default export
(export_statement
  "default"
  (#set! fact "route")
  (#set! method "PAGE")
  (#set! path_from "nextjs-page")) @fact
