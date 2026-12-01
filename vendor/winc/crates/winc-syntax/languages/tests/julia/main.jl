#= block
   comment =#
function greet(name::String)
    println("Hello, $name and $(length(name))")
end
@time greet("x")
