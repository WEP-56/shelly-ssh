def name = 'single $notExpanded'
println "Hello $name ${name.size()}"
task build(type: Copy) {
    from 'src'
}
