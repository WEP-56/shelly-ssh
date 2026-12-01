-module(app).
% comment
greet(Name) -> io:format("Hello, ~s~n", [Name]), 'quoted atom'.
