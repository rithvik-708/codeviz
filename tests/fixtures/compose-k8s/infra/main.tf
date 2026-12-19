terraform {
  required_providers {
    aws = {
      source = "hashicorp/aws"
    }
  }
}

resource "aws_db_instance" "shop" {
  identifier     = "shop"
  engine         = "postgres"
  engine_version = "16.4"
  instance_class = "db.t4g.medium"
}

resource "aws_sqs_queue" "emails" {
  name = "emails"
}
