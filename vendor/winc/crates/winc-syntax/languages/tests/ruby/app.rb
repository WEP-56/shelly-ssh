# frozen_string_literal: true
=begin
block comment
=end
class Greeter < Base::Struct
  attr_reader :name
  def greet(who = "world") = "Hello, #{who}! #{@name} #{$stdout}"
  WORDS = %w[a b c] + %i(x y)
  PATTERN = /a+b/i
  SQL = <<~EOS
    SELECT #{name}
  EOS
end
