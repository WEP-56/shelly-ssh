import 'package:flutter/material.dart';
@immutable
class App extends StatelessWidget {
  final raw = r'C:\dir';
  String greet(String n) => 'Hi $n ${n.length}';
}
