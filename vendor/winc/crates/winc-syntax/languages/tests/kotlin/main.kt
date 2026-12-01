package demo
/* outer /* nested */ still */
data class User(val name: String)
fun greet(u: User) = "Hello, $name and ${u.name.length}!"
val raw = """multi
line $x"""
