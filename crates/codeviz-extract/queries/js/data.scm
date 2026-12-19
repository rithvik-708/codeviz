; Data access: ORMs, query builders, raw SQL, Redis and MongoDB clients.

; Prisma: prisma.order.findMany(...) / this.prisma.order.create / db.user.update
(call_expression
  function: (member_expression
    object: (member_expression
      object: [(identifier) (member_expression)] @_db
      property: (property_identifier) @entity)
    property: (property_identifier) @op)
  (#match? @_db "(prisma|db)$")
  (#any-of? @op "findMany" "findUnique" "findFirst" "findUniqueOrThrow" "findFirstOrThrow" "create" "createMany" "update" "updateMany" "upsert" "delete" "deleteMany" "count" "aggregate" "groupBy")
  (#set! fact "data")
  (#set! store "Prisma")) @fact

; Model classes (Mongoose, Sequelize, TypeORM active record): Order.findById(...).
; Only in files that import an ORM or a models module: `Tabs.find(...)` is not data access.
(call_expression
  function: (member_expression
    object: (identifier) @entity
    property: (property_identifier) @op)
  (#match? @entity "^[A-Z][a-z][A-Za-z0-9]*$")
  (#not-any-of? @entity "Object" "Array" "Promise" "Math" "JSON" "Date" "Reflect" "Number" "String" "React" "Intl" "Buffer" "URL" "Response" "Request" "NextResponse" "Symbol" "Map" "Set" "Error")
  (#any-of? @op "find" "findOne" "findById" "findByIdAndUpdate" "findByIdAndDelete" "findOneAndUpdate" "findOneAndDelete" "findAll" "findByPk" "insertMany" "updateOne" "updateMany" "deleteOne" "deleteMany" "countDocuments" "aggregate" "bulkCreate" "destroy")
  (#set! requires "mongoose | sequelize | typeorm | models/ | /models | .model")
  (#set! fact "data")
  (#set! store "ORM")) @fact

; Drizzle: db.select().from(orders) / db.insert(orders) / tx.update(orders) / db.delete(orders)
(call_expression
  function: (member_expression
    object: (call_expression
      function: (member_expression property: (property_identifier) @_s))
    property: (property_identifier) @_f)
  arguments: (arguments . (identifier) @entity)
  (#any-of? @_s "select" "selectDistinct")
  (#eq? @_f "from")
  (#set! requires "drizzle")
  (#set! fact "data")
  (#set! store "Drizzle")
  (#set! op "read")) @fact

(call_expression
  function: (member_expression
    object: [(identifier) (member_expression)] @_db
    property: (property_identifier) @op)
  arguments: (arguments . (identifier) @entity)
  (#match? @_db "(db|tx|trx)$")
  (#any-of? @op "insert" "update" "delete")
  (#set! requires "drizzle")
  (#set! fact "data")
  (#set! store "Drizzle")) @fact

; TypeORM: getRepository(Order) / dataSource.getRepository(Order)
(call_expression
  function: [(identifier) @_g (member_expression property: (property_identifier) @_g)]
  arguments: (arguments . (identifier) @entity)
  (#eq? @_g "getRepository")
  (#set! fact "data")
  (#set! store "TypeORM")
  (#set! op "use")) @fact

; Nest + TypeORM: @InjectRepository(Order) / Nest + Mongoose: @InjectModel(Order.name)
(decorator
  (call_expression
    function: (identifier) @_i
    arguments: (arguments . [(identifier) (member_expression object: (identifier))] @entity))
  (#any-of? @_i "InjectRepository" "InjectModel")
  (#set! fact "data")
  (#set! store "ORM")
  (#set! op "use")) @fact

; Raw SQL: pool.query("SELECT ..."), db.execute(...), knex.raw(...), prisma.$queryRaw(...)
(call_expression
  function: (member_expression property: (property_identifier) @_q)
  arguments: (arguments . (_) @sql)
  (#any-of? @_q "query" "execute" "raw" "prepare" "exec" "$queryRaw" "$executeRaw" "$queryRawUnsafe" "$executeRawUnsafe" "unsafe")
  (#set! fact "data")) @fact

; Tagged templates: sql`SELECT ...` / prisma.$queryRaw`...`
(call_expression
  function: [(identifier) @_s (member_expression property: (property_identifier) @_s)]
  arguments: (template_string) @sql
  (#any-of? @_s "sql" "SQL" "$queryRaw" "$executeRaw")
  (#set! fact "data")) @fact

; MongoDB driver: db.collection("orders").find(...)
(call_expression
  function: (member_expression
    object: (call_expression
      function: (member_expression property: (property_identifier) @_c)
      arguments: (arguments . (string) @entity))
    property: (property_identifier) @op)
  (#eq? @_c "collection")
  (#set! requires "mongo")
  (#set! fact "data")
  (#set! store "MongoDB")) @fact

; Redis clients: new Redis(...) (ioredis), createClient(...) (redis)
((new_expression constructor: (identifier) @_r) @fact
  (#eq? @_r "Redis")
  (#set! requires "redis")
  (#set! fact "data") (#set! store "Redis") (#set! op "use"))

((call_expression function: (identifier) @_r) @fact
  (#eq? @_r "createClient")
  (#set! requires "redis")
  (#set! fact "data") (#set! store "Redis") (#set! op "use"))
