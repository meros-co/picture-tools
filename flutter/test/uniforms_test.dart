import 'dart:convert';
import 'dart:io';

import 'package:flutter_test/flutter_test.dart';
import 'package:meros_picture_tools/meros_picture_tools.dart';

/// The Dart packing against the Rust crate's (test vectors it generates).
void main() {
  final vectors = (jsonDecode(File('test/fixtures/uniform_vectors.json').readAsStringSync())['vectors'] as List)
      .cast<Map<String, dynamic>>();

  for (final v in vectors) {
    test('uniforms match the Rust crate: ${v['name']}', () {
      final params = PictureToolsParams.fromJson(v['params'] as Map<String, dynamic>);
      final size = (v['size'] as List).cast<num>();
      final floats = params.uniforms(
        width: size[0].toDouble(),
        height: size[1].toDouble(),
        lutSize: v['lut_size'] as int,
        timeS: (v['time'] as num).toDouble(),
      );
      final want = (v['floats'] as List).cast<num>();
      expect(floats.length, want.length);
      for (var i = 0; i < want.length; i++) {
        expect(floats[i], closeTo(want[i].toDouble(), 1e-6), reason: 'float $i');
      }
    });
  }

  test('the uniform count is the table\'s', () {
    final table = jsonDecode(File('../shaders/uniforms.json').readAsStringSync());
    expect(const PictureToolsParams().uniforms(width: 1, height: 1).length, table['floats']);
  });

  test('peaking without a color in JSON is red, in 65 floats', () {
    final p = PictureToolsParams.fromJson({
      'peaking': {'threshold': 0.12},
    });
    expect(p.peaking!.color, [1.0, 0.0, 0.0]);
    final u = p.uniforms(width: 1, height: 1);
    expect(u.length, 65);
    expect(u.sublist(61, 64), [1.0, 0.0, 0.0]);
  });

  test('the peaking step comes last, 1 when left out or not above 0', () {
    double step(PictureToolsParams p) => p.uniforms(width: 1, height: 1).last;
    expect(step(const PictureToolsParams()), 1);
    expect(step(PictureToolsParams.fromJson({})), 1);
    expect(step(PictureToolsParams.fromJson({'peaking_step': 4})), 4);
    expect(step(const PictureToolsParams(peakingStep: 2.5)), 2.5);
    for (final bad in [0.0, -1.0, double.nan, double.infinity]) {
      expect(step(PictureToolsParams(peakingStep: bad)), 1);
    }
  });

  test('identity is the Rust crate\'s rule', () {
    expect(const PictureToolsParams().isIdentity, isTrue);
    expect(const PictureToolsParams(peaking: Peaking(0)).isIdentity, isTrue);
    expect(const PictureToolsParams(peaking: Peaking(-0.1)).isIdentity, isTrue);
    expect(const PictureToolsParams(peaking: Peaking(0.1)).isIdentity, isFalse);
    expect(const PictureToolsParams(lut: true).isIdentity, isFalse);
    expect(const PictureToolsParams(zebras: [Zebra(0.95)]).isIdentity, isFalse);
  });
}
