resource "aws_instance" "web" {
  ami   = "ami-${var.region}"
  count = 2
  # comment
  tags = {
    Name = "web"
  }
}
