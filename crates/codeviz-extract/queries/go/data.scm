;; requires: gorm.io | database/sql | jmoiron/sqlx | jackc/pgx | go-redis | mongo-driver | ent

; GORM: db.Create(&order) / db.Where(...).Find(&orders) / db.First(&o, id).
; The entity comes from a type only: db.Delete(&Order{}, id).
(call_expression
  function: (selector_expression field: (field_identifier) @op)
  arguments: (argument_list . (unary_expression operand: (identifier)))
  (#any-of? @op "Create" "Save" "First" "Find" "Take" "Last" "Delete" "Updates" "FirstOrCreate" "CreateInBatches")
  (#set! requires "gorm.io")
  (#set! fact "data")
  (#set! store "GORM")) @fact

(call_expression
  function: (selector_expression field: (field_identifier) @op)
  arguments: (argument_list . (unary_expression operand: (composite_literal type: (type_identifier) @entity)))
  (#any-of? @op "Create" "Save" "First" "Find" "Take" "Last" "Delete" "Updates" "FirstOrCreate" "CreateInBatches")
  (#set! requires "gorm.io")
  (#set! fact "data")
  (#set! store "GORM")) @fact

; db.Model(&Order{}).Where(...).Update(...)
(call_expression
  function: (selector_expression field: (field_identifier) @_m)
  arguments: (argument_list . (unary_expression operand: (composite_literal type: (type_identifier) @entity)))
  (#eq? @_m "Model")
  (#set! requires "gorm.io")
  (#set! fact "data")
  (#set! store "GORM")
  (#set! op "write")) @fact

; database/sql, sqlx, pgx: db.Query("SELECT ...") / db.ExecContext(ctx, "INSERT ...")
(call_expression
  function: (selector_expression field: (field_identifier) @_q)
  arguments: (argument_list . [(interpreted_string_literal) (raw_string_literal)] @sql)
  (#any-of? @_q "Query" "QueryRow" "Exec" "Prepare" "Get" "Select" "NamedExec" "MustExec" "Queryx" "QueryRowx")
  (#set! fact "data")) @fact

(call_expression
  function: (selector_expression field: (field_identifier) @_q)
  arguments: (argument_list . (_) . [(interpreted_string_literal) (raw_string_literal)] @sql)
  (#any-of? @_q "QueryContext" "QueryRowContext" "ExecContext" "PrepareContext" "GetContext" "SelectContext" "NamedExecContext" "Query" "QueryRow" "Exec" "Get" "Select")
  (#set! fact "data")) @fact

; go-redis: redis.NewClient(&redis.Options{...})
(call_expression
  function: (selector_expression
    operand: (identifier) @_r
    field: (field_identifier) @_n)
  (#eq? @_r "redis")
  (#any-of? @_n "NewClient" "NewClusterClient" "NewUniversalClient" "NewFailoverClient")
  (#set! requires "go-redis")
  (#set! fact "data")
  (#set! store "Redis")
  (#set! op "use")) @fact

; mongo-driver: client.Database("shop").Collection("orders")
(call_expression
  function: (selector_expression field: (field_identifier) @_c)
  arguments: (argument_list . (interpreted_string_literal) @entity)
  (#eq? @_c "Collection")
  (#set! requires "mongo-driver")
  (#set! fact "data")
  (#set! store "MongoDB")
  (#set! op "use")) @fact

; mongo-driver: coll.InsertOne(ctx, doc) / s.items.UpdateOne(ctx, filter, update).
; Names only the driver uses, so GORM's Find and First are not taken.
(call_expression
  function: (selector_expression field: (field_identifier) @op)
  arguments: (argument_list . (_))
  (#any-of? @op "InsertOne" "InsertMany" "UpdateOne" "UpdateMany" "UpdateByID" "ReplaceOne" "DeleteOne" "DeleteMany" "FindOne" "FindOneAndUpdate" "FindOneAndDelete" "FindOneAndReplace" "CountDocuments" "Aggregate" "BulkWrite")
  (#set! requires "mongo-driver")
  (#set! fact "data")
  (#set! store "MongoDB")) @fact
