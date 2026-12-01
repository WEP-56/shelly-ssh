<?php
#[Attribute]
class User {
    public function show($id): string {
        $name = "User {$id} and $id";   // comment
        return <<<EOT
        Value: $name
        EOT;
    }
}
