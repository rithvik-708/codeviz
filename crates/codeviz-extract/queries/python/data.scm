;; requires: sqlalchemy | sqlmodel | django | psycopg | sqlite3 | pymongo | motor | redis | asyncpg | peewee | tortoise | databases | pymysql | MySQLdb | aiosqlite

; Django ORM: Order.objects.filter(...)
(call
  function: (attribute
    object: (attribute
      object: (identifier) @entity
      attribute: (identifier) @_o)
    attribute: (identifier) @op)
  (#eq? @_o "objects")
  (#set! fact "data")
  (#set! store "Django ORM")) @fact

; SQLAlchemy: session.query(Order)
(call
  function: (attribute attribute: (identifier) @_q)
  arguments: (argument_list . (identifier) @entity)
  (#eq? @_q "query")
  (#match? @entity "^[A-Z]")
  (#set! fact "data")
  (#set! store "SQLAlchemy")
  (#set! op "read")) @fact

; SQLAlchemy 2 / SQLModel: select(Order), insert(Order), update(Order), delete(Order)
(call
  function: (identifier) @op
  arguments: (argument_list . (identifier) @entity)
  (#any-of? @op "select" "insert" "update" "delete")
  (#match? @entity "^[A-Z]")
  (#set! fact "data")
  (#set! store "SQLAlchemy")) @fact

; Raw SQL: cursor.execute("SELECT ..."), conn.fetch(...), session.execute(text("..."))
(call
  function: (attribute attribute: (identifier) @_e)
  arguments: (argument_list . (_) @sql)
  (#any-of? @_e "execute" "executemany" "executescript" "fetch" "fetchrow" "fetchval" "fetch_all" "fetch_one" "raw")
  (#set! fact "data")) @fact

; pymongo / motor: db.orders.find(...)
(call
  function: (attribute
    object: (attribute
      object: (identifier) @_db
      attribute: (identifier) @entity)
    attribute: (identifier) @op)
  (#match? @_db "(db|database|mongo)$")
  (#any-of? @op "find" "find_one" "insert_one" "insert_many" "update_one" "update_many" "delete_one" "delete_many" "aggregate" "count_documents" "replace_one" "find_one_and_update" "find_one_and_delete")
  (#set! fact "data")
  (#set! store "MongoDB")) @fact

; Redis clients
((call function: [(identifier) (attribute)] @_f) @fact
  (#match? @_f "^((redis\\.(asyncio\\.)?)?(Strict)?Redis(\\.from_url)?|aioredis\\.from_url|redis\\.from_url)$")
  (#set! fact "data")
  (#set! store "Redis")
  (#set! op "use"))
