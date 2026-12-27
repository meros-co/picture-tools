import 'dart:convert';
import 'dart:io';
import 'dart:typed_data';
import 'dart:ui' as ui;

import 'package:flutter/widgets.dart';
import 'package:flutter_test/flutter_test.dart';
import 'package:meros_picture_tools/meros_picture_tools.dart';

Future<ui.Image> _image(int w, int h, Uint8List rgba) async {
  final buffer = await ui.ImmutableBuffer.fromUint8List(rgba);
  final d = ui.ImageDescriptor.raw(buffer, width: w, height: h, pixelFormat: ui.PixelFormat.rgba8888);
  final codec = await d.instantiateCodec();
  return (await codec.getNextFrame()).image;
}

Future<Uint8List> _draw(ui.FragmentShader shader, int w, int h) async {
  final recorder = ui.PictureRecorder();
  ui.Canvas(recorder).drawRect(Rect.fromLTWH(0, 0, w.toDouble(), h.toDouble()), ui.Paint()..shader = shader);
  final out = await recorder.endRecording().toImage(w, h);
  return (await out.toByteData(format: ui.ImageByteFormat.rawStraightRgba))!.buffer.asUint8List();
}

int _beyond2(Uint8List a, Uint8List b) => [
      for (var i = 0; i < b.length; i++)
        if (i % 4 != 3 && (a[i] - b[i]).abs() > 2) i,
    ].length;

/// What the filter sets on the shader, and what it does around it.
void main() {
  final data = jsonDecode(File('test/fixtures/shader_cases.json').readAsStringSync()) as Map<String, dynamic>;
  final w = data['w'] as int, h = data['h'] as int;
  final cases = (data['cases'] as List).cast<Map<String, dynamic>>();

  testWidgets('configure draws the cases without a LUT from their params, with or without the size', (tester) async {
    await tester.runAsync(() async {
      final program = await ui.FragmentProgram.fromAsset('shaders/picture_tools.frag');
      final input = await _image(w, h, base64Decode(data['image'] as String));
      final blank = await PictureToolsProgram.blank();
      for (final c in cases.where((c) => c['lut'] == null)) {
        for (final setSize in [true, false]) {
          final shader = program.fragmentShader();
          shader.setImageSampler(0, input, filterQuality: ui.FilterQuality.none);
          // Without setSize the engine sets the first two floats; the size
          // given here must not replace them.
          shader
            ..setFloat(0, w.toDouble())
            ..setFloat(1, h.toDouble());
          PictureToolsProgram.configure(
            shader,
            PictureToolsParams.fromJson(c['params'] as Map<String, dynamic>),
            width: setSize ? w.toDouble() : 7,
            height: setSize ? h.toDouble() : 7,
            blank: blank,
            timeS: (c['time'] as num).toDouble(),
            setSize: setSize,
          );
          final out = await _draw(shader, w, h);
          expect(_beyond2(out, base64Decode(c['expected'] as String)), 0, reason: '${c['name']}, setSize $setSize');
        }
      }
    });
  });

  testWidgets('a picture enlarged 4 times marks the edges of the original with a step of 4', (tester) async {
    await tester.runAsync(() async {
      Uint8List enlarged(Uint8List px) => Uint8List.fromList([
            for (var y = 0; y < h * 4; y++)
              for (var x = 0; x < w * 4; x++)
                for (var c = 0; c < 4; c++) px[(y ~/ 4 * w + x ~/ 4) * 4 + c],
          ]);
      final peaking = cases.firstWhere((c) => c['name'] == 'peaking');
      final shader = (await ui.FragmentProgram.fromAsset('shaders/picture_tools.frag')).fragmentShader();
      final input = await _image(w * 4, h * 4, enlarged(base64Decode(data['image'] as String)));
      shader.setImageSampler(0, input, filterQuality: ui.FilterQuality.none);
      PictureToolsProgram.configure(
        shader,
        PictureToolsParams.fromJson({...peaking['params'] as Map<String, dynamic>, 'peaking_step': 4}),
        width: w * 4.0,
        height: h * 4.0,
        blank: await PictureToolsProgram.blank(),
        setSize: true,
      );
      final out = await _draw(shader, w * 4, h * 4);
      expect(_beyond2(out, enlarged(base64Decode(peaking['expected'] as String))), 0);
    });
  });

  testWidgets('without shader image filters the child is shown as it is', (tester) async {
    expect(ui.ImageFilter.isShaderFilterSupported, isFalse, reason: 'the test renderer has none');
    await tester.pumpWidget(const PictureToolsFilter(
      params: PictureToolsParams(zebras: [Zebra(0.9)]),
      child: SizedBox(key: Key('picture')),
    ));
    await tester.pump();
    expect(find.byKey(const Key('picture')), findsOneWidget);
    expect(find.byType(ImageFiltered), findsNothing);
  });

  testWidgets('only animated zebras keep drawing', (tester) async {
    Future<void> show(PictureToolsParams p) =>
        tester.pumpWidget(PictureToolsFilter(params: p, child: const SizedBox()));
    await show(const PictureToolsParams(zebras: [Zebra(0.9)]));
    await tester.pump();
    expect(tester.binding.hasScheduledFrame, isFalse);
    await show(const PictureToolsParams(zebras: [Zebra(0.9)], zebraStyle: AnimatedZebras()));
    await tester.pump(const Duration(milliseconds: 16));
    expect(tester.binding.hasScheduledFrame, isTrue);
    await show(const PictureToolsParams(zebras: [Zebra(0.9)]));
    await tester.pump();
    expect(tester.binding.hasScheduledFrame, isFalse);
  });
}
