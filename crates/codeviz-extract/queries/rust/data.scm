;; requires: sqlx | diesel | redis | tokio_postgres | postgres | rusqlite | mongodb | sea_orm

; sqlx::query!("SELECT ...") / query_as!(Order, "SELECT ...")
(macro_invocation
  macro: [(identifier) @_m (scoped_identifier name: (identifier) @_m)]
  (token_tree [(string_literal) (raw_string_literal)] @sql)
  (#any-of? @_m "query" "query_as" "query_scalar" "query_unchecked" "query_as_unchecked")
  (#set! fact "data")) @fact

; sqlx::query("SELECT ...") / sqlx::query_as::<_, Order>("...")
(call_expression
  function: [(identifier) @_f
             (scoped_identifier name: (identifier) @_f)
             (generic_function function: [(identifier) @_f (scoped_identifier name: (identifier) @_f)])]
  arguments: (arguments . [(string_literal) (raw_string_literal)] @sql)
  (#any-of? @_f "query" "query_as" "query_scalar")
  (#set! fact "data")) @fact

; tokio-postgres / rusqlite: client.query("SELECT ...", &[])
(call_expression
  function: (field_expression field: (field_identifier) @_q)
  arguments: (arguments . (_) @sql) @fact
  (#any-of? @_q "query" "query_one" "query_opt" "execute" "prepare" "query_row" "batch_execute")
  (#set! fact "data"))

; diesel::insert_into(orders::table) / diesel::update(...) / diesel::delete(...)
(call_expression
  function: [(identifier) @_d (scoped_identifier name: (identifier) @_d)]
  arguments: (arguments
    . (scoped_identifier path: (identifier) @entity name: (identifier) @_t))
  (#any-of? @_d "insert_into" "update" "delete")
  (#eq? @_t "table")
  (#set! fact "data")
  (#set! store "Diesel")
  (#set! op "write")) @fact

; redis::Client::open(url)
((scoped_identifier) @_f @fact
  (#match? @_f "^redis::(Client::open|aio::)")
  (#set! fact "data") (#set! store "Redis") (#set! op "use"))

; mongodb::Client::with_uri_str(url)
((scoped_identifier) @_f @fact
  (#match? @_f "^mongodb::Client::with_")
  (#set! fact "data") (#set! store "MongoDB") (#set! op "use"))
